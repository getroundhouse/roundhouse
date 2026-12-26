# The Windows and Linux app ships Microsoft's ONNX Runtime, with the Eigen inside it

**Status:** Decided, and built. [onnxruntime-eigen-sse2.md](onnxruntime-eigen-sse2.md) proposes an exception for the SSE2 comparison fix.
**First recorded:** 2026-12-07, in #3429.

The Windows installer and the Linux AppImage carry ONNX Runtime's library beside the app, where dictation's encoder loads it. It's Microsoft's build, from the `Microsoft.ML.OnnxRuntime` package on NuGet. ONNX Runtime is under MIT, but Eigen is built into it, and Eigen is under MPL-2.0. MPL-2.0 is otherwise allowed only from crates.io, as [no-strong-copyleft.md](no-strong-copyleft.md) says. So this is the second exception to that record, beside the AppImage runtime.

**Eigen ships as its source has it.** ONNX Runtime 1.24.4 builds Eigen's commit `1d8b82b0740839c0de7f1242a3585e3390ff5f33` with two patches. They change Eigen's code for IBM Z processors, and add a check of byte order whose little-endian branch is Eigen's own code. So x64 and ARM compile Eigen unchanged.

**Where Eigen's source is goes with the library,** as MPL-2.0 §3.2 asks. A note beside the library names Eigen's commit on `gitlab.com/libeigen/eigen`, and the two patches go beside it. The repository keeps the patches, in `tools/package/onnxruntime/`, since the repository they came from is no longer reachable.

## Chosen over

- **Downloading ONNX Runtime from NuGet when dictation turns on.** The package is 125 MB, for a library of 14 to 22 MB, and the app would need code to unzip it.
- **Shipping no ONNX Runtime.** Dictation on Windows and Linux would wait for a runtime under permissive licences only, and nothing has measured one.

## What it costs

- **A new ONNX Runtime means finding its Eigen again:** the commit it builds, and the patches it applies, so the note and the patches stay true.
- **`tools/policy` can't see the licences inside the library,** since it isn't a crate. Microsoft's `ThirdPartyNotices.txt`, which ships beside it, lists them.
