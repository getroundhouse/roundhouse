"""A made-up padded window and NeMo's log-mel features for it, which the app's `mel.rs` tests its own against: half a
second of a tone sweep with noise, then padding."""

import pathlib

import numpy as np

from .windows import HOP, SAMPLE_RATE

FOLDER = pathlib.Path(__file__).resolve().parents[3] / "crates/model-asr-nemotron/src/sweep"
# A whole number of hops, so the last frame of audio reaches into the padding.
AUDIO = SAMPLE_RATE // 2
PADDING = 10 * HOP
SEED = 3418


def audio() -> np.ndarray:
    """16-bit samples, so the app's test reads exactly what NeMo heard: a sweep from 100 Hz to 7 kHz, and noise, so
    every filter has some of it."""
    rng = np.random.default_rng(SEED)
    seconds = np.arange(AUDIO) / SAMPLE_RATE
    low, high, length = 100.0, 7_000.0, AUDIO / SAMPLE_RATE
    phase = 2 * np.pi * (low * seconds + (high - low) * seconds**2 / (2 * length))
    signal = 0.5 * np.sin(phase) + 0.05 * rng.standard_normal(AUDIO)
    return np.round(np.clip(signal, -1, 1) * 32_767).astype(np.int16)


def write(folder: pathlib.Path) -> None:
    """Writes `audio.npy`, the samples, and `features.npy`, NeMo's features for them followed by `PADDING` zeros, as
    `[128, frames]` f32."""
    from .check import Nemo

    samples = audio()
    mel, length = Nemo().mel(samples.astype(np.float32) / 32_768, AUDIO + PADDING, AUDIO)
    if length != AUDIO // HOP:
        raise SystemExit(f"NeMo counted {length} frames of audio, not {AUDIO // HOP}")
    folder.mkdir(parents=True, exist_ok=True)
    np.save(folder / "audio.npy", samples)
    np.save(folder / "features.npy", mel[0].astype(np.float32))
    print(f"wrote {folder}, its last sample {samples[-1]}")
