# Dictation runs its encoder on the CPU on Windows and Linux, at 8 bits

**Status:** Decided. Not built. That ONNX Runtime ships under MIT alone is corrected by [onnxruntime-with-eigen.md](onnxruntime-with-eigen.md), since the Eigen inside it is under MPL-2.0.
**First recorded:** 2026-12-07, in #3413.

On Windows and Linux, ONNX Runtime runs dictation's encoder on the CPU, from the 8-bit ONNX file of our export. Every machine downloads the same 662 MB file. The app ships only ONNX Runtime's own library, which is under MIT. A GPU may come later, through Windows ML, as #3423 asks.

**The CPU keeps up.** On a Ryzen 9 9950X3D, the encoder's call for a live step at 70/2/5 takes 59 ms at 4 threads and 65 ms at 16, of the 160 ms a step has. A machine too slow for 70/2/5 gets a wider window, which the app picks as it runs.

**8 bits is the fastest on a CPU.** At 4 threads, fp16 took 142 ms and 3.8 GB of memory, and fp32 took 134 ms. 8 bits was within noise of NeMo's text on 50 sentences each of English and French.

## Chosen over

- **DirectML on a discrete GPU, with the fp16 encoder, and the CPU elsewhere.** It took 22 ms a step on an RTX 5080, but:
  - Only a discrete GPU helps. The 9950X3D's built-in graphics took 419 ms, so the app would need a rule for which adapters to use.
  - Each machine would download the encoder for its device: 1,249 MB of fp16, or 662 MB of 8 bits.
  - Microsoft no longer develops DirectML, and ONNX Runtime's DirectML build stops at 1.24.4, so the app's ONNX Runtime would be held there.
  - `DirectML.dll` is under Microsoft's own licence for passing it on, not an open one.
  - Its 8-bit encoder wrote no live text for one clip of five.
- **Measuring Windows ML before choosing.** It may run each GPU through its maker's own provider, but nothing here has run it yet, and the CPU keeps up without it. #3423 asks it.
- **fp16 or fp32 on the CPU.** They give exactly NeMo's text, but they took about twice as long as 8 bits, and fp16 took 3.8 GB.
