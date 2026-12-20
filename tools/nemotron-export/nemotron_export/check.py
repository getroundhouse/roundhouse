"""Compares an export with NeMo: the encoder's outputs, frame by frame, and the transcripts decoded from them.

NeMo's side is its own model run as NeMo runs it: offline with full context, and streaming with the window's context
set on the encoder and the window unpadded, as `speech_to_text_streaming_infer_rnnt.py` does. The export's side is each
runtime's encoder given a padded window, decoded by `reference.py` from the exported files: the ONNX encoder told the
window's `attention_mask`, and the Core ML encoder's function for the window, on the Neural Engine.
"""

import json
import pathlib
import re
import time
import unicodedata

import numpy as np

from . import checkpoint, reference, shared
from .export import RUNTIMES
from .windows import OFFLINE_SAMPLES, STEP, Context, Decoded, windows

LIVE = [Context(70, 2, 5), Context(70, 7, 7)]
# Each sample clip's language, by NeMo's prompt numbers, which `crates/model-asr-nemotron/src/prompt.rs` uses too.
PROMPTS = {"en": 0, "fr": 8, "de": 9, "es": 3}
SAMPLES = {
    "jfk": "en",
    "fleurs-en": "en",
    "product-names": "en",
    "dots": "en",
    "fleurs-fr": "fr",
    "fleurs-de": "de",
    "german": "de",
    "fleurs-es": "es",
}
FLEURS = {"en": "en_us", "fr": "fr_fr"}
# How much of each sample clip is streamed through NeMo, which takes most of the check's time.
STREAMED_SAMPLES = 30 * 16_000


class Nemo:
    def __init__(self):
        import torch
        from nemo.utils import logging

        torch.set_grad_enabled(False)
        # Fewer threads than cores, which is faster on a machine that's busy with other work.
        torch.set_num_threads(4)
        # It warns on every window that the context isn't one it was configured with, which buffered streaming sets.
        logging.setLevel(logging.ERROR)
        self.torch = torch
        self.model = checkpoint.load(checkpoint.download())

    def mel(self, audio: np.ndarray, samples: int, audio_samples: int):
        """NeMo's features for `audio` zero-padded to `samples`, of which `audio_samples` are audio."""
        padded = np.zeros(samples, dtype=np.float32)
        padded[:audio_samples] = audio[:audio_samples]
        mel, length = self.model.preprocessor(
            input_signal=self.torch.from_numpy(padded)[None], length=self.torch.tensor([audio_samples])
        )
        return mel.numpy(), int(length[0])

    def encode(self, audio: np.ndarray, prompt: int, context: Context | None):
        """NeMo's encoder output for `audio`, unpadded, with the language prompt applied."""
        sizes = [context.left, context.chunk, context.right] if context else [-1, -1, -1]
        self.model.encoder.set_default_att_context_size(sizes)
        encoded, length = self.model(
            input_signal=self.torch.from_numpy(np.ascontiguousarray(audio))[None],
            input_signal_length=self.torch.tensor([len(audio)]),
            prompt_indices=self.torch.tensor([prompt]),
        )
        return encoded[0].numpy(), int(length[0])

    def greedy(self, encoded: np.ndarray, length: int) -> list[int]:
        """NeMo's own greedy decoding, to check `reference.Greedy` against."""
        self.model.encoder.set_default_att_context_size([-1, -1, -1])
        hypotheses = self.model.decoding.rnnt_decoder_predictions_tensor(
            encoder_output=self.torch.from_numpy(encoded)[None], encoded_lengths=self.torch.tensor([length])
        )
        hypothesis = hypotheses[0] if isinstance(hypotheses, list) else hypotheses[0][0]
        return [int(t) for t in hypothesis.y_sequence]


class Differences:
    """The largest and mean absolute difference over every compared value."""

    def __init__(self):
        self.largest, self.total, self.count = 0.0, 0.0, 0

    def add(self, a: np.ndarray, b: np.ndarray) -> None:
        d = np.abs(a.astype(np.float64) - b.astype(np.float64))
        self.largest = max(self.largest, float(d.max()))
        self.total += float(d.sum())
        self.count += d.size

    def summary(self) -> dict:
        return {"max": self.largest, "mean": self.total / max(self.count, 1)}


def read(path: pathlib.Path) -> np.ndarray:
    import soundfile

    audio, rate = soundfile.read(str(path), dtype="float32")
    if rate != 16_000 or audio.ndim != 1:
        raise SystemExit(f"{path} isn't 16 kHz mono")
    return audio


def encoders(out: pathlib.Path, runtimes: list[str], precisions: list[str]) -> dict:
    """Each runtime's encoder at each of `precisions` it has, by a label such as "coreml int8"."""
    return {
        f"{runtime} {precision}": RUNTIMES[runtime].Encoder(out / RUNTIMES[runtime].FILES[precision])
        for runtime in runtimes
        for precision in precisions
        if precision in RUNTIMES[runtime].FILES
    }


def offline_window(nemo, encoder, audio, prompt):
    """The offline pass over at most the first 15 s, as the app runs it."""
    piece = audio[:OFFLINE_SAMPLES]
    mel, mel_length = nemo.mel(piece, OFFLINE_SAMPLES, len(piece))
    encoded, length = encoder.run(mel, mel_length, prompt, None)
    return encoded[0], length


def live_windows(nemo, encoder, audio, prompt, context):
    """Each window's encoder output from the export, from NeMo, and the window."""
    for window in windows(len(audio), context):
        piece = audio[window.start * STEP : window.end]
        mel, mel_length = nemo.mel(piece, context.samples, len(piece))
        encoded, length = encoder.run(mel, mel_length, prompt, context)
        yield window, encoded[0], length


def streamed(transducer, context, outputs):
    """Decodes the frames of each window the app would, from `outputs` of `(window, encoded, length)`."""
    greedy, decoded = reference.Greedy(transducer), Decoded(context)
    for window, encoded, length in outputs:
        frames = decoded.frames(window, window.start + length)
        greedy.decode(encoded[:, frames.start - window.start : frames.stop - window.start])
    return greedy.tokens


def words(text: str) -> list[str]:
    """Lowercased, without punctuation, as FLEURS' `transcription` is written."""
    text = "".join(" " if unicodedata.category(c).startswith("P") and c != "'" else c for c in text.lower())
    return re.sub(r"\s+", " ", text.replace("’", "'")).split()


def errors(reference_words: list[str], heard: list[str]) -> int:
    row = list(range(len(heard) + 1))
    for i, word in enumerate(reference_words, 1):
        previous, row[0] = row[0], i
        for j, other in enumerate(heard, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (word != other))
    return row[-1]


def check(out: pathlib.Path, clips: pathlib.Path, precisions: list[str], runtimes: list[str], fleurs: int) -> None:
    started = time.time()
    nemo = Nemo()
    vocabulary = reference.read_vocabulary(out / shared.VOCABULARY)
    transducer = reference.Transducer(out / shared.TRANSDUCER)
    report = {"tensors": {}, "transcripts": {}, "transducer": {}, "fleurs": {}}
    results = out / "check"
    results.mkdir(exist_ok=True)

    # The exported transducer against NeMo's, through NeMo's own greedy decoding on NeMo's encoder output.
    full = results / "transducer-float32.safetensors"
    shared.write_transducer(nemo.model, full, "float32")
    transducer_f32 = reference.Transducer(full)
    full.unlink()
    embedding = transducer.embed[reference.BLANK]
    report["transducer"]["blank_embedding_is_zero"] = bool(not embedding.any())

    references = {}
    for name, language in SAMPLES.items():
        audio = read(clips / "samples" / f"{name}.wav")[:STREAMED_SAMPLES]
        prompt = PROMPTS[language]
        encoded, length = nemo.encode(audio[:OFFLINE_SAMPLES], prompt, None)
        nemo_tokens = nemo.greedy(encoded, length)
        ours = {}
        for label, t in [("exported", transducer), ("float32", transducer_f32)]:
            greedy = reference.Greedy(t)
            greedy.decode(encoded[:, :length])
            ours[label] = greedy.tokens
        live = {}
        for context in LIVE:
            outputs = []
            for window in windows(len(audio), context):
                e, n = nemo.encode(audio[window.start * STEP : window.end], prompt, context)
                outputs.append((window, e, n))
            live[str(context)] = (outputs, streamed(transducer, context, outputs))
        references[name] = (audio, prompt, encoded, length, live)
        report["transducer"][name] = {
            "nemo_greedy_equals_exported": nemo_tokens == ours["exported"],
            "nemo_greedy_equals_float32": nemo_tokens == ours["float32"],
        }
        report["transcripts"][name] = {
            "nemo offline": reference.text(vocabulary, nemo_tokens),
            **{f"nemo {c}": reference.text(vocabulary, live[c][1]) for c in live},
        }
        print(f"{name}: {reference.text(vocabulary, nemo_tokens)}", flush=True)

    checked = encoders(out, runtimes, precisions)
    for label, encoder in checked.items():
        contexts = [c for c in LIVE if encoder.takes(c)]
        offline, streaming = Differences(), {str(c): Differences() for c in contexts}
        for name, (audio, prompt, encoded, length, live) in references.items():
            ours, n = offline_window(nemo, encoder, audio, prompt)
            if n != length:
                raise SystemExit(f"{label} offline {name}: {n} frames, NeMo {length}")
            offline.add(ours[:, :n], encoded[:, :n])
            greedy = reference.Greedy(transducer)
            greedy.decode(ours[:, :n])
            report["transcripts"][name][f"{label} offline"] = reference.text(vocabulary, greedy.tokens)
            for context in contexts:
                theirs, _ = live[str(context)]
                outputs = list(live_windows(nemo, encoder, audio, prompt, context))
                for (_, e, n), (_, ref, ref_n) in zip(outputs, theirs, strict=True):
                    if n != ref_n:
                        raise SystemExit(f"{label} {context} {name}: {n} frames, NeMo {ref_n}")
                    streaming[str(context)].add(e[:, :n], ref[:, :n])
                tokens = streamed(transducer, context, outputs)
                report["transcripts"][name][f"{label} {context}"] = reference.text(vocabulary, tokens)
            print(f"{label} {name} done", flush=True)
        report["tensors"][label] = {
            "offline": offline.summary(),
            **{c: d.summary() for c, d in streaming.items()},
        }
        print(label, json.dumps(report["tensors"][label]), flush=True)

    if fleurs:
        report["fleurs"] = score_fleurs(nemo, out, clips, checked, fleurs, transducer)

    report["seconds"] = time.time() - started
    (results / "report.json").write_text(json.dumps(report, indent=1, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({k: report[k] for k in ["tensors", "transducer", "fleurs"]}, indent=1, ensure_ascii=False))


def fleurs_clips(clips: pathlib.Path, language: str, count: int):
    """The first `count` clips of FLEURS' test split no longer than the offline pass, each sentence once."""
    import io

    import pyarrow.parquet as pq
    import soundfile

    table = pq.read_table(clips / "fleurs" / f"{FLEURS[language]}-test.parquet")
    seen, found = set(), []
    for row in table.to_pylist():
        if row["id"] in seen or row["num_samples"] > OFFLINE_SAMPLES:
            continue
        seen.add(row["id"])
        audio, rate = soundfile.read(io.BytesIO(row["audio"]["bytes"]), dtype="float32")
        assert rate == 16_000
        found.append((row["id"], audio, row["transcription"]))
        if len(found) == count:
            break
    return found


def score_fleurs(nemo, out, clips, checked, count, transducer):
    """Words wrong in the offline pass and live at 70/2/5, for NeMo offline and each encoder checked."""
    vocabulary = reference.read_vocabulary(out / shared.VOCABULARY)
    context = LIVE[0]
    scores = {}
    for language in FLEURS:
        prompt = PROMPTS[language]
        totals: dict[str, list[int]] = {}
        differing: dict[str, int] = {}
        clips_used = fleurs_clips(clips, language, count)
        for _, audio, truth in clips_used:
            expected = words(truth)
            heard = {}
            encoded, length = nemo.encode(audio, prompt, None)
            greedy = reference.Greedy(transducer)
            greedy.decode(encoded[:, :length])
            heard["nemo offline"] = greedy.tokens
            for label, encoder in checked.items():
                ours, n = offline_window(nemo, encoder, audio, prompt)
                greedy = reference.Greedy(transducer)
                greedy.decode(ours[:, :n])
                heard[f"{label} offline"] = greedy.tokens
                outputs = list(live_windows(nemo, encoder, audio, prompt, context))
                heard[f"{label} {context}"] = streamed(transducer, context, outputs)
            for label, tokens in heard.items():
                total = totals.setdefault(label, [0, 0])
                total[0] += errors(expected, words(reference.text(vocabulary, tokens)))
                total[1] += len(expected)
                # NeMo isn't streamed here, so a live transcript is compared with the ONNX encoder's at fp32.
                mode = label.rsplit(" ", 1)[1]
                against = "nemo offline" if mode == "offline" else f"onnx fp32 {mode}"
                if label != against and not label.startswith("nemo") and tokens != heard.get(against, tokens):
                    differing[label] = differing.get(label, 0) + 1
        scores[language] = {
            "clips": len(clips_used),
            "words": next(iter(totals.values()))[1],
            "wer": {label: round(100 * e / n, 2) for label, (e, n) in totals.items()},
            "transcripts_differing_from_nemo": differing,
        }
        print(language, json.dumps(scores[language]), flush=True)
    return scores
