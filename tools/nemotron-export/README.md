# nemotron-export

Makes the app's own copy of NVIDIA's dictation model, [nemotron-labs-unified-asr-0.6b](https://huggingface.co/nvidia/nemotron-labs-unified-asr-0.6b), and checks it against NVIDIA's NeMo. The speech eval times an export with the engine the app runs, as `docs/reference/commands.md` says. The tool writes an export folder that holds:

- the files every platform downloads: `vocab.json`, and `transducer.safetensors` with the prediction and joint networks;
- one encoder for each runtime: ONNX's, for Windows and Linux, at fp32, fp16 and 8 bits, and Core ML's, for the Mac, iPhone and iPad, at fp16 and 8 bits.

[`CONTRACT.md`](CONTRACT.md) says what each file holds, and what the app gives the encoder and gets back. The tool copies it into every export.

**One ONNX encoder serves the live windows and the offline pass.** NeMo's buffered streaming differs from its offline pass only in its attention mask, so the encoder takes that mask as an input, `attention_mask`, which the app builds for whatever window it chooses. `CONTRACT.md` gives the rule, and `nemotron_export/masks.py` is its reference.

**Core ML's encoder has a function for each window.** The Neural Engine runs only fixed shapes, so the model holds one function for the live 70/2/5 window and one for the 15 s offline pass, each with its mask built in. Core ML Tools' `save_multifunction` stores the weights they share once, so the 8-bit model is 605 MB rather than twice that. Loading a function by name needs macOS 15 or iOS 18. The Neural Engine still keeps a copy of the weights for each function it loads.

**It's in Python because the model and its converters are.** NVIDIA defines the model only in NeMo, on PyTorch, and the tool exports NeMo's own encoder rather than a copy of it. PyTorch's ONNX export, ONNX Runtime's 8-bit and fp16 conversions, and Apple's Core ML Tools, which a Core ML target needs, are Python packages too. A tool in Rust would have to rebuild the encoder by hand for each runtime, and would still need NeMo to check it. The tool runs only when the checkpoint or a precision changes, and never ships in the app.

## Running it

It's Python, run with [uv](https://docs.astral.sh/uv/). The checkpoint, the Python environment and the exports are gigabytes, so they stay out of the repository, in `~/Library/Caches/roundhouse-nemotron-export/`, or the folder `NEMOTRON_EXPORT_CACHE` names. Point uv's environment there too:

```sh
export UV_PROJECT_ENVIRONMENT=~/Library/Caches/roundhouse-nemotron-export/venv
cd tools/nemotron-export
uv run --group nemo --group coreml python -m nemotron_export export   # Writes the export to out/ in the cache folder
uv run --group nemo --group coreml python -m nemotron_export check --fleurs 50
uv run --group nemo python -m nemotron_export sweep    # Writes the log-mel fixture to crates/model-asr-nemotron/src/sweep/
uv run --group publish python -m nemotron_export publish
```

- **`export`** downloads the checkpoint at the revision `nemotron_export/checkpoint.py` pins, checks its SHA-256, and writes every file. Each runtime's encoder takes about two minutes on an M4 Max. `--runtimes onnx` or `--runtimes coreml` writes one runtime's, and only a Mac can compile Core ML's.
- **`check`** runs NeMo and the export on the same windows. It compares their encoder outputs frame by frame, offline and at 70/2/5 and 70/7/7, for each runtime and precision. Core ML's has no 70/7/7 window, and runs on the Neural Engine, so only on a Mac. It decodes both with `nemotron_export/reference.py`, which reads only the exported files, and checks that against NeMo's own greedy decoding. It writes `check/report.json` in the export. It reads clips from `clips/` in the cache folder: `samples/` holds 16 kHz WAVs named in `check.py`, and `fleurs/` FLEURS' English and French test splits, as Hugging Face's Parquet files.
- **`sweep`** writes the fixture `mel.rs`'s tests compare its features with: half a second of a made-up tone sweep with noise, then padding, and NeMo's features for that window. It's the same bytes each time.
- **`publish`** uploads what the app downloads to [`getroundhouse/nemotron-labs-unified-asr-0.6b`](https://huggingface.co/getroundhouse/nemotron-labs-unified-asr-0.6b) on Hugging Face, as one revision. That's `vocab.json` and `transducer.safetensors`, `onnx/encoder-int8.onnx` for Windows and Linux, and `coreml/encoder-int8.mlmodelc` for Apple's systems, file by file, at the paths the export has them. It refuses to change a file the repository's head already has, unless `--replace PATH` names it, since every platform's pin moves to the revision it makes, and a file that changed unasked, such as the ONNX encoder when only Core ML's was meant to, would reach the app unnoticed. Beside them go `CONTRACT.md`, NVIDIA's `LICENSE.md` and a model card, from `nemotron_export/card.md`. It prints the revision, and each downloaded file's size and SHA-256, which `ModelFiles` in `crates/model-asr-nemotron` pins. It needs a Hugging Face login that can write to the repository, as `hf auth login` makes.

**NeMo** must be at least 3.1.0 so its pointwise layers trace as matrix multiplies, which the ONNX exporter quantizes to 8 bits. [pyproject.toml](pyproject.toml) pins the version.

**ONNX Runtime** in [pyproject.toml](pyproject.toml) matches the version [the app and speech eval use](../onnxruntime-fetch.sh).
Renovate proposes both in one PR. Check the [Eigen source and patches](../package/onnxruntime/) against the commit in the NuGet package before updating its checksum. [The decision to ship Eigen](../../docs/decisions/onnxruntime-with-eigen.md) covers unchanged code on x64 and ARM.

Review telemetry before moving past 1.28. [Microsoft's 1.29 builds](https://github.com/microsoft/onnxruntime/blob/v1.29.0/docs/Privacy.md#disabling-telemetry) can send a startup event on Linux before an API call can disable telemetry. Setting `ORT_DISABLE_TELEMETRY=1` before loading the library prevents that.

**Core ML Tools is 9.0,** in the `coreml` group. It holds NumPy below 2.4, since it converts one-element arrays with `int()`, which NumPy 2.4 refuses. It warns that it was tested with PyTorch only up to 2.7, and `check` is what shows the conversion is right.

## Adding a runtime

A runtime's encoder takes what `CONTRACT.md` says. It traces `nemotron_export.encoder.Encoder`, which is NeMo's encoder with `attention_mask` as an input, as `onnx_target.py` does, or `FixedWindow`, which builds one window's mask in, as `coreml_target.py` does. Its module lists its precisions in `FILES`, writes them with `export`, and runs them for `check` with an `Encoder`. `RUNTIMES` in `export.py` names it.

## Licences

The model is under [OpenMDW-1.1](https://github.com/OpenMDW/OpenMDW/blob/main/1.1/LICENSE.OpenMDW-1.1), which lets anyone convert it and pass the result on. A copy passed on, such as one on Hugging Face, has to carry the licence's text and NVIDIA's notices: "Copyright (c) 2026 NVIDIA CORPORATION & AFFILIATES. All rights reserved." from the model's `LICENSE.md`. So `publish` uploads NVIDIA's `LICENSE.md`, which holds both, from the revision `checkpoint.py` pins.

NeMo, ONNX, safetensors and `huggingface_hub` are under Apache-2.0, ONNX Runtime and onnxscript under MIT, and PyTorch, NumPy, soundfile and Core ML Tools under BSD-3-Clause, with parts of PyTorch and NumPy under other permissive licences. The tool is never shipped, so none of them reaches the app through it.
