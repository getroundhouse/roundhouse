# nemotron-export

Makes the app's own copy of NVIDIA's dictation model, [nemotron-labs-unified-asr-0.6b](https://huggingface.co/nvidia/nemotron-labs-unified-asr-0.6b), checks it against NVIDIA's NeMo, and times it. It writes an export folder that holds:

- the files every platform downloads: `vocab.json`, and `transducer.safetensors` with the prediction and joint networks;
- one encoder for each runtime. ONNX, for Windows and Linux, is the only one so far, at fp32, fp16 and 8 bits.

[`CONTRACT.md`](CONTRACT.md) says what each file holds, and what the app gives the encoder and gets back. The tool copies it into every export.

**One ONNX encoder serves the live windows and the offline pass.** NeMo's buffered streaming differs from its offline pass only in its attention mask, so the encoder takes that mask as an input, `attention_mask`, which the app builds for whatever window it chooses. `CONTRACT.md` gives the rule, and `nemotron_export/masks.py` is its reference.

**It's in Python because the model and its converters are.** NVIDIA defines the model only in NeMo, on PyTorch, and the tool exports NeMo's own encoder rather than a copy of it. PyTorch's ONNX export, ONNX Runtime's 8-bit and fp16 conversions, and Apple's Core ML Tools, which a Core ML target needs, are Python packages too. A tool in Rust would have to rebuild the encoder by hand for each runtime, and would still need NeMo to check it. The tool runs only when the checkpoint or a precision changes, and never ships in the app.

## Running it

It's Python, run with [uv](https://docs.astral.sh/uv/). The checkpoint, the Python environment and the exports are gigabytes, so they stay out of the repository, in `~/Library/Caches/roundhouse-nemotron-export/`, or the folder `NEMOTRON_EXPORT_CACHE` names. Point uv's environment there too:

```sh
export UV_PROJECT_ENVIRONMENT=~/Library/Caches/roundhouse-nemotron-export/venv
cd tools/nemotron-export
uv run --group nemo python -m nemotron_export export   # Writes the export to out/ in the cache folder
uv run --group nemo python -m nemotron_export check --fleurs 50
uv run python -m nemotron_export bench --precision int8 --window 70-2-5 --device cpu --threads 4
uv run --group nemo python -m nemotron_export sweep    # Writes the log-mel fixture to crates/model-asr-nemotron/src/sweep/
uv run --group publish python -m nemotron_export publish
```

- **`export`** downloads the checkpoint at the revision `nemotron_export/checkpoint.py` pins, checks its SHA-256, and writes every file. It takes about two minutes on an M4 Max.
- **`check`** runs NeMo and the export on the same windows. It compares their encoder outputs frame by frame, offline and at 70/2/5 and 70/7/7, for each precision. It decodes both with `nemotron_export/reference.py`, which reads only the exported files, and checks that against NeMo's own greedy decoding. It writes `check/report.json` in the export. It reads clips from `clips/` in the cache folder: `samples/` holds 16 kHz WAVs named in `check.py`, and `fleurs/` FLEURS' English and French test splits, as Hugging Face's Parquet files.
- **`sweep`** writes the fixture `mel.rs`'s tests compare its features with: half a second of a made-up tone sweep with noise, then padding, and NeMo's features for that window. It's the same bytes each time.
- **`bench`** times one encoder call in a separate process, so the load time and peak memory it gives are the encoder's alone. It needs only ONNX Runtime, so `uv run` without `--group nemo` installs no NeMo, as on a machine that only times. It times the CPU, which is what Windows and Linux run the encoder on, as `docs/decisions/dictation-encoder-on-the-cpu.md` says.
- **`publish`** uploads what Windows and Linux download to [`getroundhouse/nemotron-labs-unified-asr-0.6b`](https://huggingface.co/getroundhouse/nemotron-labs-unified-asr-0.6b) on Hugging Face, as one revision. That's `vocab.json`, `transducer.safetensors` and `onnx/encoder-int8.onnx`, at the paths the export has them. Beside them go `CONTRACT.md`, NVIDIA's `LICENSE.md` and a model card, from `nemotron_export/card.md`. It prints the revision, and each downloaded file's size and SHA-256, which `ModelFiles` in `crates/model-asr-nemotron` pins. It needs a Hugging Face login that can write to the repository, as `hf auth login` makes.

**NeMo is its 3.0.0 release,** the first that loads the unified checkpoint, pinned in `pyproject.toml`.

**ONNX Runtime is 1.24.4,** the version `tools/onnxruntime-fetch.sh` gives the app's tests and the speech eval.

## Adding a runtime

A runtime's encoder takes what `CONTRACT.md` says. It traces `nemotron_export.encoder.Encoder`, which is NeMo's encoder with `attention_mask` as an input, as `onnx_target.py` does. A Core ML target goes beside it as `coreml_target.py`, with its precisions in `FILES`, and `export.py` and `check.py` call it as they call ONNX's.

## Licences

The model is under [OpenMDW-1.1](https://github.com/OpenMDW/OpenMDW/blob/main/1.1/LICENSE.OpenMDW-1.1), which lets anyone convert it and pass the result on. A copy passed on, such as one on Hugging Face, has to carry the licence's text and NVIDIA's notices: "Copyright (c) 2026 NVIDIA CORPORATION & AFFILIATES. All rights reserved." from the model's `LICENSE.md`. So `publish` uploads NVIDIA's `LICENSE.md`, which holds both, from the revision `checkpoint.py` pins.

NeMo, ONNX, safetensors and `huggingface_hub` are under Apache-2.0, ONNX Runtime and onnxscript under MIT, and PyTorch, NumPy and soundfile under BSD-3-Clause, with parts of PyTorch and NumPy under other permissive licences. The tool is never shipped, so none of them reaches the app through it.
