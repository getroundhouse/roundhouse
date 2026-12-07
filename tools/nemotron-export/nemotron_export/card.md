---
license: other
license_name: openmdw-1.1
license_link: LICENSE.md
base_model: $checkpoint
base_model_relation: quantized
pipeline_tag: automatic-speech-recognition
library_name: onnx
language:
  - bg
  - cs
  - da
  - de
  - el
  - en
  - es
  - et
  - fi
  - fr
  - hr
  - hu
  - it
  - lt
  - lv
  - mt
  - nl
  - pl
  - pt
  - ro
  - ru
  - sk
  - sl
  - sv
  - uk
tags:
  - streaming-asr
  - onnx
  - coreml
---

# nemotron-labs-unified-asr-0.6b for Roundhouse

This is our conversion of NVIDIA's [nemotron-labs-unified-asr-0.6b](https://huggingface.co/$checkpoint), for dictation in [Roundhouse](https://github.com/getroundhouse/roundhouse). The app downloads the encoder for its system, the weights and the vocabulary at a pinned revision, and hears what's dictated with them on the device, so no sound leaves it. It isn't NVIDIA's release.

Roundhouse's [`nemotron-export`](https://github.com/getroundhouse/roundhouse/tree/main/tools/nemotron-export) made them from NVIDIA's checkpoint at revision [`$revision`](https://huggingface.co/$checkpoint/tree/$revision), and checked them against NVIDIA's NeMo.

| File | What it holds |
|---|---|
| `onnx/encoder-int8.onnx` | The encoder, for ONNX Runtime, with each matrix multiply in 8 bits. Roundhouse runs it on the CPU on Windows and Linux |
| `coreml/encoder-int8.mlmodelc` | The encoder, for Core ML, compiled: one model with a function for each window, `live_70_2_5` and `offline_15s`, which share its weights, stored in 8 bits. Roundhouse runs it on the Neural Engine on macOS and iOS |
| `transducer.safetensors` | The prediction and joint networks' weights, in fp16 |
| `vocab.json` | Each token's number to its SentencePiece piece |
| `CONTRACT.md` | What each file holds, and what the encoder takes and gives back |
| `LICENSE.md` | The model's licence, with NVIDIA's notice |

The ONNX encoder serves both live text and each piece's final text, since its `attention_mask` input chooses the window, and the Core ML one has a function for each, since the Neural Engine runs only fixed shapes. `CONTRACT.md` gives the mask's rule, and each function's window. It also describes the export's other files, such as the encoders in fp16 and fp32, which aren't here.

## Licence

NVIDIA's model is under the [OpenMDW License Agreement, version 1.1](LICENSE.md). The agreement asks a copy passed on to carry its text and NVIDIA's notices, so `LICENSE.md` holds both, as NVIDIA's copy of the model has it:

$notice
