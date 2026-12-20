"""Writes an export: the shared files, the masks the app's tests compare with, and each runtime's encoder."""

import pathlib
import shutil

import numpy as np

from . import checkpoint, coreml_target, masks, onnx_target, shared
from .windows import Context, mel_frames, window_samples

CONTRACT = pathlib.Path(__file__).resolve().parent.parent / "CONTRACT.md"

# The windows whose masks are written for the app's tests: the live window, the wider one, and the offline pass.
MASKS = {
    "70-2-5": Context(70, 2, 5),
    "70-7-7": Context(70, 7, 7),
    "offline-15s": None,
}

# Each runtime's encoder, which writes the precisions in its `FILES`.
RUNTIMES = {"onnx": onnx_target, "coreml": coreml_target}


def write_masks(out: pathlib.Path) -> None:
    folder = out / "masks"
    folder.mkdir(parents=True, exist_ok=True)
    for name, context in MASKS.items():
        frames = masks.encoder_frames(mel_frames(window_samples(context)))
        np.save(folder / f"{name}.npy", masks.for_window(frames, context))


def export(out: pathlib.Path, precisions: list[str], transducer_dtype: str, runtimes: list[str]) -> None:
    import torch

    torch.set_grad_enabled(False)
    out.mkdir(parents=True, exist_ok=True)
    model = checkpoint.load(checkpoint.download())
    shared.write_vocabulary(model, out / shared.VOCABULARY)
    shared.write_transducer(model, out / shared.TRANSDUCER, transducer_dtype)
    write_masks(out)
    shutil.copyfile(CONTRACT, out / "CONTRACT.md")
    for runtime in runtimes:
        target = RUNTIMES[runtime]
        if its := [p for p in precisions if p in target.FILES]:
            target.export(model, out, its)
