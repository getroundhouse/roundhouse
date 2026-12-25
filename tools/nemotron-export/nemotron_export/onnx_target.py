"""The ONNX encoder that Windows and Linux run with ONNX Runtime, at each precision."""

import pathlib
import tempfile

import numpy as np

from . import masks
from .windows import Context

INPUTS = ["mel", "mel_length", "prompt_id", "attention_mask"]
OUTPUTS = ["encoder", "encoder_length"]
# The first opset with `LayerNormalization`, so each of the encoder's layer norms is one operator.
OPSET = 17
# Where each precision is written in the output folder.
FILES = {
    "fp32": "onnx/encoder-fp32.onnx",
    "fp16": "onnx/encoder-fp16.onnx",
    "int8": "onnx/encoder-int8.onnx",
}


def export(model, out: pathlib.Path, precisions: list[str]) -> None:
    """Writes the encoder at each of `precisions`, converted from the fp32 one, which is kept only if it's asked for."""
    fp32 = out / FILES["fp32"]
    export_fp32(model, fp32)
    if "fp16" in precisions:
        convert_fp16(fp32, out / FILES["fp16"])
    if "int8" in precisions:
        quantize_int8(fp32, out / FILES["int8"])
    if "fp32" not in precisions:
        fp32.unlink()
        fp32.with_name(fp32.name + ".data").unlink()


def export_fp32(model, path: pathlib.Path) -> None:
    """Traces the encoder at 15 s, with the window's length free, so one graph serves every window."""
    import onnx
    import torch

    from .encoder import Encoder, example_inputs

    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as scratch, torch.no_grad():
        # The exporter writes each large tensor to a separate file beside the graph.
        traced = pathlib.Path(scratch) / "encoder.onnx"
        torch.onnx.export(
            Encoder(model),
            example_inputs(1501, 1400, context=Context(70, 7, 7)),
            str(traced),
            input_names=INPUTS,
            output_names=OUTPUTS,
            dynamic_axes={
                "mel": {2: "mel_frames"},
                "attention_mask": {1: "frames", 2: "frames"},
                "encoder": {2: "frames"},
            },
            opset_version=OPSET,
            dynamo=False,
        )
        graph = onnx.load(str(traced))
    # Over 2 GB, past what one protobuf file holds, so the weights go beside it in one file, which `onnx` would add to
    # rather than replace.
    weights = path.with_name(path.name + ".data")
    weights.unlink(missing_ok=True)
    onnx.save(graph, str(path), save_as_external_data=True, all_tensors_to_one_file=True, location=weights.name)


def convert_fp16(fp32: pathlib.Path, path: pathlib.Path) -> None:
    """Weights and arithmetic in fp16, with the inputs and outputs left as `CONTRACT.md` gives them."""
    import onnx
    from onnxruntime.transformers.float16 import convert_float_to_float16

    # Shape inference would have to hold the fp32 graph in one protobuf message, past its 2 GB.
    graph = convert_float_to_float16(onnx.load(str(fp32)), keep_io_types=True, disable_shape_infer=True)
    onnx.save(graph, str(path))


def quantize_int8(fp32: pathlib.Path, path: pathlib.Path) -> None:
    """8-bit weights for each matrix multiply, per output channel, with the activations quantized as each call runs."""
    from onnxruntime.quantization import QuantType, quantize_dynamic

    quantize_dynamic(
        str(fp32),
        str(path),
        op_types_to_quantize=["MatMul"],
        per_channel=True,
        weight_type=QuantType.QInt8,
        extra_options={"MatMulConstBOnly": True},
    )


def session(path: pathlib.Path, providers=("CPUExecutionProvider",), threads: int = 0):
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.intra_op_num_threads = threads
    return ort.InferenceSession(str(path), options, providers=list(providers))


def run(session, mel: np.ndarray, mel_length: int, prompt: int, mask: np.ndarray):
    encoded, length = session.run(
        OUTPUTS,
        {
            "mel": mel.astype(np.float32),
            "mel_length": np.array([mel_length], dtype=np.int32),
            "prompt_id": np.array([prompt], dtype=np.int32),
            "attention_mask": mask.astype(np.int32),
        },
    )
    return encoded, int(length[0])


class Encoder:
    """The encoder in `path`, which takes any window, run on the CPU."""

    def __init__(self, path: pathlib.Path):
        self.session = session(path)

    def takes(self, context: Context | None) -> bool:
        return True

    def run(self, mel: np.ndarray, mel_length: int, prompt: int, context: Context | None):
        return run(
            self.session, mel, mel_length, prompt, masks.for_window(masks.encoder_frames(mel.shape[-1]), context)
        )
