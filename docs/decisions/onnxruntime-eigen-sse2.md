# Ship Microsoft's fix for 64-bit comparisons in Eigen

**Status:** Decided by the owner on 2026-12-25. Replaces the unchanged-code condition in [onnxruntime-with-eigen.md](onnxruntime-with-eigen.md) for this fix.
**First recorded:** 2026-12-25, in #4454.

The Windows and Linux packages can include the Eigen in Microsoft's ONNX Runtime 1.32.0. The exception to [the licence rule](no-strong-copyleft.md) extends to one change compiled on x64.

Microsoft builds Eigen 5.0.1 with an IBM Z warning fix and a backport of [Eigen's SSE2 fix](https://gitlab.com/libeigen/eigen/-/merge_requests/2831). Without SSE4.2, Eigen compared the low halves of signed 64-bit integers as signed. That could order 2147483649 before zero. The patch compares the low halves as unsigned. Neither patch changes ARM code.

## Chosen over

- **Staying on 1.28.0.** It keeps the smaller libraries but misses fixes to model validation and memory safety.
- **Taking 1.30.0 or 1.31.1.** Both keep the earlier Eigen source but lack the comparison fix and 1.32's improvements to session initialization. Both need [telemetry disabled](../reference/onnxruntime.md).

## What it costs

Publish the exact changes to Eigen under MPL-2.0. The [source notice and patches](../../tools/package/onnxruntime/) beside the library give the source archive, its commit and how to apply both patches. Check the source and compiled changes again on each upgrade.
