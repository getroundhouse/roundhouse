"""The Core ML encoder that the Mac, iPhone and iPad run on the Neural Engine, at each precision.

The Neural Engine runs only fixed shapes, so each window the app runs is a separate function with its attention mask
baked in. Both go in one model, which stores the weights they share once.
"""

import pathlib
import tempfile

import numpy as np

from .windows import Context, mel_frames, window_samples

# Each function, by the name the app loads it by, and its window's context, or none for the offline pass.
FUNCTIONS = {
    "live_70_2_5": Context(70, 2, 5),
    "offline_15s": None,
}
# Where each precision is written in the output folder, compiled, as the app loads it.
FILES = {
    "fp16": "coreml/encoder-fp16.mlmodelc",
    "int8": "coreml/encoder-int8.mlmodelc",
}


def export(model, out: pathlib.Path, precisions: list[str]) -> None:
    """Converts each window's function, quantizes it for `int8`, and writes one compiled model for each precision."""
    import coremltools as ct

    with tempfile.TemporaryDirectory(dir=out) as scratch:
        scratch = pathlib.Path(scratch)
        for name, context in FUNCTIONS.items():
            fp16 = convert(model, context)
            fp16.save(str(scratch / f"{name}-fp16.mlpackage"))
            if "int8" in precisions:
                quantized(fp16).save(str(scratch / f"{name}-int8.mlpackage"))
        for precision in precisions:
            functions = ct.utils.MultiFunctionDescriptor()
            for name in FUNCTIONS:
                functions.add_function(str(scratch / f"{name}-{precision}.mlpackage"), "main", name)
            functions.default_function_name = next(iter(FUNCTIONS))
            package = scratch / f"encoder-{precision}.mlpackage"
            ct.utils.save_multifunction(functions, str(package))
            path = out / FILES[precision]
            path.parent.mkdir(parents=True, exist_ok=True)
            ct.utils.compile_model(str(package), str(path))


def convert(model, context: Context | None):
    """The function for one window, at fp16, with its inputs and outputs as `CONTRACT.md` gives them."""
    import coremltools as ct
    import torch

    from .encoder import Encoder, FixedWindow, example_inputs

    frames = mel_frames(window_samples(context))
    mel, mel_length, prompt_id, mask = example_inputs(frames, frames - 100, context=context)
    with torch.no_grad():
        traced = torch.jit.trace(FixedWindow(Encoder(model), mask), (mel, mel_length, prompt_id))
    return ct.convert(
        traced,
        inputs=[
            ct.TensorType(name="mel", shape=tuple(mel.shape), dtype=np.float32),
            ct.TensorType(name="mel_length", shape=(1,), dtype=np.int32),
            ct.TensorType(name="prompt_id", shape=(1,), dtype=np.int32),
        ],
        outputs=[ct.TensorType(name="encoder", dtype=np.float32), ct.TensorType(name="encoder_length", dtype=np.int32)],
        convert_to="mlprogram",
        compute_precision=ct.precision.FLOAT16,
        # With macOS 15, the first that load a function of a model by name, so the windows share one model.
        minimum_deployment_target=ct.target.iOS18,
        # Only for the copy Core ML Tools loads to return, which is saved rather than run.
        compute_units=ct.ComputeUnit.CPU_ONLY,
    )


def quantized(fp16):
    """Weights stored in 8 bits, per output channel, and computed in fp16."""
    import coremltools as ct

    config = ct.optimize.coreml.OptimizationConfig(
        global_config=ct.optimize.coreml.OpLinearQuantizerConfig(mode="linear_symmetric", granularity="per_channel")
    )
    return ct.optimize.coreml.linear_quantize_weights(fp16, config)


class Encoder:
    """Each function of the compiled model in `path`, by its window, as the app loads them: on the CPU and the Neural
    Engine, since Core ML fails on the GPU with 8-bit weights."""

    # A workaround for a bug in Core ML Tools 9.0. It hands Core ML each input's NumPy memory, and lets go of the array
    # on Core ML's own thread, without Python's lock, once Core ML is done with it. Freed there, it corrupts Python's
    # heap and the check crashes at random, so the last inputs are kept, far more than Core ML holds at once, and the
    # array is never freed on that thread. This goes once Core ML Tools takes Python's lock to let go of an input.
    KEPT = 256

    def __init__(self, path: pathlib.Path):
        import collections

        import coremltools as ct

        self.functions = {
            context: ct.models.CompiledMLModel(str(path), compute_units=ct.ComputeUnit.CPU_AND_NE, function_name=name)
            for name, context in FUNCTIONS.items()
        }
        self.kept = collections.deque(maxlen=self.KEPT)

    def takes(self, context: Context | None) -> bool:
        return context in self.functions

    def run(self, mel: np.ndarray, mel_length: int, prompt: int, context: Context | None):
        inputs = {
            "mel": mel.astype(np.float32),
            "mel_length": np.array([mel_length], dtype=np.int32),
            "prompt_id": np.array([prompt], dtype=np.int32),
        }
        outputs = self.functions[context].predict(inputs)
        self.kept.append(inputs)
        return outputs["encoder"], int(outputs["encoder_length"][0])
