"""Writes an export: the shared files, the masks the app's tests compare with, and each runtime's encoder."""

import pathlib
import shutil

import numpy as np

from . import checkpoint, masks, onnx_target, shared
from .windows import HOP, OFFLINE_SAMPLES, Context

CONTRACT = pathlib.Path(__file__).resolve().parent.parent / "CONTRACT.md"

# The windows whose masks are written for the app's tests: the live window, the wider one, and the offline pass.
MASKS = {
    "70-2-5": Context(70, 2, 5),
    "70-7-7": Context(70, 7, 7),
    "offline-15s": None,
}


def mel_frames(samples: int) -> int:
    return samples // HOP + 1


def write_masks(out: pathlib.Path) -> None:
    folder = out / "masks"
    folder.mkdir(parents=True, exist_ok=True)
    for name, context in MASKS.items():
        samples = context.samples if context else OFFLINE_SAMPLES
        frames = masks.encoder_frames(mel_frames(samples))
        sizes = (context.left, context.chunk, context.right) if context else ()
        np.save(folder / f"{name}.npy", masks.attention_mask(frames, *sizes))


def export(out: pathlib.Path, precisions: list[str], transducer_dtype: str) -> None:
    import torch

    torch.set_grad_enabled(False)
    out.mkdir(parents=True, exist_ok=True)
    model = checkpoint.load(checkpoint.download())
    shared.write_vocabulary(model, out / shared.VOCABULARY)
    shared.write_transducer(model, out / shared.TRANSDUCER, transducer_dtype)
    write_masks(out)
    shutil.copyfile(CONTRACT, out / "CONTRACT.md")

    fp32 = out / onnx_target.FILES["fp32"]
    onnx_target.export_fp32(model, fp32)
    if "fp16" in precisions:
        onnx_target.convert_fp16(fp32, out / onnx_target.FILES["fp16"])
    if "int8" in precisions:
        onnx_target.quantize_int8(fp32, out / onnx_target.FILES["int8"])
    if "fp32" not in precisions:
        fp32.unlink()
        fp32.with_name(fp32.name + ".data").unlink()
