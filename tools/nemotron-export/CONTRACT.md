# The export's contract

What the app reads from an export of nemotron-labs-unified-asr-0.6b made by `nemotron-export`. The export's folder holds:

| File | What it is |
|---|---|
| `vocab.json` | Each token's number, as a string, to its SentencePiece piece |
| `transducer.safetensors` | The prediction and joint networks' weights |
| `coreml/encoder-int8.mlmodelc` | The encoder for Core ML, compiled, with a function for each window. Its weights are stored once for both, in 8 bits per output channel, and it computes in fp16 |
| `coreml/encoder-fp16.mlmodelc` | The same encoder with its weights in fp16 |
| `onnx/encoder-int8.onnx` | The encoder for ONNX Runtime, with each matrix multiply in 8 bits: its weights stored in 8 bits, per output channel, and its input quantized as it runs. Unlike Core ML's 8 bits, which store the weights in 8 bits and compute in fp16 |
| `onnx/encoder-fp16.onnx` | The same encoder in fp16 |
| `onnx/encoder-fp32.onnx` | The same encoder in fp32, with its weights in `encoder-fp32.onnx.data` beside it |
| `masks/*.npy` | `attention_mask` for the 70/2/5 and 70/7/7 windows and the 15 s offline pass, for the app's tests |

## The ONNX encoder

One graph serves the live windows and the offline pass, at any length. ONNX opset 17. Every precision takes and gives the same types.

| Input | Type | Shape | What it holds |
|---|---|---|---|
| `mel` | f32 | `[1, 128, T]` | The log-mel features of `Mel::features` in `crates/model-asr-nemotron/src/mel.rs`, filter-major, zero after the audio |
| `mel_length` | i32 | `[1]` | How many of the `T` frames are audio: `Features::audio_frames` |
| `prompt_id` | i32 | `[1]` | The language's prompt number, as `Prompt::of` in `crates/model-asr-nemotron/src/prompt.rs` gives it: 0 for English, 127 to leave it to the model |
| `attention_mask` | i32 | `[1, F, F]` | Which encoder frames each frame may attend to: 1 where it may, 0 where it may not |

| Output | Type | Shape | What it holds |
|---|---|---|---|
| `encoder` | f32 | `[1, 1024, F]` | One 1,024-value column for each 80 ms, with the language prompt already applied |
| `encoder_length` | i32 | `[1]` | How many of the `F` columns come from audio. The rest are padding |

**`F` is `T` divided by 8, rounded up.** A window of `N` samples has `T = N / 160 + 1` mel frames, so the 70/2/5 window of 98,560 samples has 617 and `F` = 78, the 70/7/7 window of 107,520 has 673 and `F` = 85, and 15 s offline has 1,501 and `F` = 188.

**The padding is the encoder's to mask.** It masks every frame from `mel_length` on, in the attention and in the convolutions, so `attention_mask` doesn't depend on how much of the window is audio.

## The Core ML encoder

The Neural Engine runs only fixed shapes, so the model has a function for each window, with its `attention_mask` built in by the rule below. The app loads a function by its name, through `MLModelConfiguration.functionName`, which needs macOS 15 or iOS 18. It runs them on the CPU and the Neural Engine, since Core ML fails on the GPU with 8-bit weights.

| Function | Window | `T` | `F` |
|---|---|---|---|
| `live_70_2_5` | The live 70/2/5 window, 98,560 samples | 617 | 78 |
| `offline_15s` | The offline pass over 15 s, 240,000 samples | 1,501 | 188 |

Each function takes `mel`, `mel_length` and `prompt_id`, and gives `encoder` and `encoder_length`, as the ONNX encoder does, at its `T` and `F`. It takes no `attention_mask`.

## The rule for `attention_mask`

For the offline pass, every value is 1.

For a live window of `left`, `chunk` and `right` encoder frames, such as 70/2/5:

- Number the window's `F` frames from 0. Frame `i` is in the chunk that starts at `s = i - i mod chunk`.
- Row `i` is 1 from column `max(s - left, 0)` through column `s + chunk - 1 + right`, and 0 elsewhere. Columns past `F - 1` don't exist.

So in the 70/2/5 window, row 70, the first new frame, is 1 from column 0 through 76, and row 0 is 1 from column 0 through 6. This is NeMo's `chunked_limited_with_rc` mask, which its buffered streaming builds from the window's context. `nemotron_export/masks.py` is the reference, and `masks/*.npy` holds its output as int32.

NeMo's streaming changes nothing else for a window. The convolutions see the whole window, as offline, and padding a window to its full length gives the same values as NeMo's unpadded window, within 2e-6.

## `transducer.safetensors`

NeMo's tensors under NeMo's names, unchanged but for being stored as F16.

| Name | Shape |
|---|---|
| `decoder.prediction.embed.weight` | `[4096, 640]` |
| `decoder.prediction.dec_rnn.lstm.weight_ih_l0` | `[2560, 640]` |
| `decoder.prediction.dec_rnn.lstm.weight_hh_l0` | `[2560, 640]` |
| `decoder.prediction.dec_rnn.lstm.bias_ih_l0` | `[2560]` |
| `decoder.prediction.dec_rnn.lstm.bias_hh_l0` | `[2560]` |
| `decoder.prediction.dec_rnn.lstm.weight_ih_l1` | `[2560, 640]` |
| `decoder.prediction.dec_rnn.lstm.weight_hh_l1` | `[2560, 640]` |
| `decoder.prediction.dec_rnn.lstm.bias_ih_l1` | `[2560]` |
| `decoder.prediction.dec_rnn.lstm.bias_hh_l1` | `[2560]` |
| `joint.enc.weight` | `[640, 1024]` |
| `joint.enc.bias` | `[640]` |
| `joint.pred.weight` | `[640, 640]` |
| `joint.pred.bias` | `[640]` |
| `joint.joint_net.2.weight` | `[4096, 640]` |
| `joint.joint_net.2.bias` | `[4096]` |

How they're used, as `nemotron_export/reference.py` does:

- **The LSTM is PyTorch's.** Each layer's 2,560 rows are four gates of 640, in the order input, forget, cell, output, and it has two biases, which add.
- **The blank is token 4095,** and its row of the embedding is all zeros. Decoding starts from the state after the blank is fed to zero states, as today.
- **The joint is `joint_net.2(relu(enc(frame) + pred(h)))`,** where `h` is the second layer's hidden state. It gives 4,096 logits, with no log-softmax.
