# Dictation runs NVIDIA's unified model from our own export, on Core ML or ONNX Runtime

**Status:** Decided. Built on Apple's systems, and not yet on Windows and Linux. Its DirectML on a Windows GPU is replaced by [dictation-encoder-on-the-cpu.md](dictation-encoder-on-the-cpu.md).
**First recorded:** 2026-12-06, in #1269.

Dictation hears speech with NVIDIA's nemotron-labs-unified-asr-0.6b, on the device. One model serves both live text and each piece's final text. Its streaming encoder rereads a window of 5.6 s of context with each step, and its offline encoder hears a piece whole.

Every platform runs files from our own export of NVIDIA's checkpoint, made by `tools/nemotron-export`. Only the encoder runs on a platform's own runtime:

- **On a Mac, an iPhone and an iPad, Core ML,** on the Neural Engine. There a live step takes about 13 ms and 2% of a core.
- **On Windows and Linux, ONNX Runtime,** through DirectML on a Windows GPU, and on the CPU otherwise. One ONNX encoder serves the live windows and the offline pass, with the window given at run time. So each machine can have the narrowest live window it keeps up with.

Everything else is Rust that every platform shares: the log-mel features, the live windows, the decoder and joint, beam search, and hint words. The vocabulary and the decoder and joint weights are the same files everywhere. So a fix to hearing, and hint words, reach every platform at once.

The export is ours so that the window, the oldest system the model runs on and the precision are our choices. It also puts every platform on the same model from one pinned checkpoint.

## Chosen over

- **NVIDIA's parakeet-tdt-0.6b-v3 and nemotron-3.5-asr-streaming-0.6b.** The first gets 32% of words wrong streamed, so it can't give live text. The second streams, but gets more wrong than the unified model at every delay, by NVIDIA's model card.
- **Other companies' exports of the same model.** FluidInference's Core ML export runs the Mac today, and until ours replaces it. It's Core ML only, though, and its two encoders each hold the same weights, fixed to one window. The only ONNX export has no live encoder.
- **transcribe.cpp, as a whole engine on Windows and Linux.** It runs this model, checked against NeMo. But its interface runs the encoder and greedy decoding together, so those platforms would lose beam search and hint words, and we'd keep two engines in step.
- **The encoder written in Rust,** on a crate such as candle. It needs no native library, but it's the most work, and it runs only on the CPU on Windows, where live text is least likely to keep up.
- **ONNX Runtime on Apple's systems too, through its Core ML provider.** It converts the model again as it loads, and nobody has measured it.
- **Apple's Core AI,** in its first beta. Its converter wired the decoder's state wrong, and the Neural Engine crashed the process on the first run.
- **sherpa-onnx.** It runs this model only in an open pull request, and downloads its native libraries while building.
- **Anthropic's speech service, which Claude Code's `/voice` uses.** It takes the person's claude.ai login, which Anthropic's terms let only Anthropic's own apps use. Only Claude has it, while chats also run Codex and opencode.
