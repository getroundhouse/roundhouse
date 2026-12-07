"""Times one encoder call for a window, run as a separate process, so the load time and peak memory are the encoder's alone.

It needs only what `pyproject.toml` lists as the project's dependencies, so a machine that only times installs no NeMo.
"""

import json
import platform
import statistics
import sys
import time

import numpy as np

from . import masks, onnx_target
from .export import MASKS, mel_frames
from .windows import OFFLINE_SAMPLES


def peak_memory() -> int:
    """The process's peak resident memory, in bytes."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [
                (name, ctypes.c_size_t)
                for name in [
                    "PeakWorkingSetSize",
                    "WorkingSetSize",
                    "QuotaPeakPagedPoolUsage",
                    "QuotaPagedPoolUsage",
                    "QuotaPeakNonPagedPoolUsage",
                    "QuotaNonPagedPoolUsage",
                    "PagefileUsage",
                    "PeakPagefileUsage",
                ]
            ]

        counters = Counters()
        counters.cb = ctypes.sizeof(counters)
        kernel = ctypes.windll.kernel32
        kernel.GetCurrentProcess.restype = wintypes.HANDLE
        kernel.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
        if not kernel.K32GetProcessMemoryInfo(kernel.GetCurrentProcess(), ctypes.byref(counters), counters.cb):
            raise OSError("Windows gave no memory counters")
        return counters.PeakWorkingSetSize
    import resource

    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    # A Mac counts it in bytes, and Linux in kilobytes.
    return peak if sys.platform == "darwin" else peak * 1024


def bench(args) -> None:
    path = args.out / onnx_target.FILES[args.precision]
    context = MASKS[args.window]
    samples = context.samples if context else OFFLINE_SAMPLES
    frames = mel_frames(samples)
    mask = masks.attention_mask(masks.encoder_frames(frames), *((context.left, context.chunk, context.right) if context else ()))
    # Speech-like levels: what the encoder does doesn't depend on what's said, only on how long the window is.
    mel = np.random.default_rng(0).standard_normal((1, 128, frames)).astype(np.float32)

    import onnxruntime as ort

    options = ort.SessionOptions()
    options.intra_op_num_threads = args.threads

    started = time.perf_counter()
    session = ort.InferenceSession(str(path), options, providers=["CPUExecutionProvider"])
    load = time.perf_counter() - started
    started = time.perf_counter()
    encoded, _ = onnx_target.run(session, mel, frames - 1, 0, mask)
    first = time.perf_counter() - started
    if args.save:
        # So runs on other machines can be compared with this one's output.
        np.save(args.save, encoded)
    steps, cpu = [], []
    for _ in range(args.runs):
        started, started_cpu = time.perf_counter(), time.process_time()
        onnx_target.run(session, mel, frames - 1, 0, mask)
        steps.append(time.perf_counter() - started)
        cpu.append(time.process_time() - started_cpu)
    size = path.stat().st_size + sum(p.stat().st_size for p in path.parent.glob(path.name + ".data"))
    print(
        json.dumps(
            {
                "machine": platform.node(),
                "precision": args.precision,
                "threads": args.threads or "default",
                "window": args.window,
                "mel_frames": frames,
                "load_s": round(load, 3),
                "first_ms": round(first * 1000, 1),
                "step_ms_median": round(statistics.median(steps) * 1000, 1),
                "step_ms_p90": round(sorted(steps)[int(0.9 * (len(steps) - 1))] * 1000, 1),
                "cpu_ms_median": round(statistics.median(cpu) * 1000, 1),
                "peak_memory_mb": round(peak_memory() / 1e6),
                "file_mb": round(size / 1e6),
                "onnxruntime": ort.__version__,
            }
        ),
        flush=True,
    )
