"""The encoder as one module for every window: NeMo's encoder and language prompt, with the attention mask an input.

NeMo's offline pass and its buffered streaming differ only in the attention mask. With `att_context_size_as_chunk`,
NeMo's streaming script sets the encoder's context to the window's, which changes `_create_masks` and nothing else:
`conv_context_style` is kept by the encoder and read nowhere, so the convolutions see the whole window either way.
The padding after a window's audio is masked by NeMo from `mel_length`, in the subsampling and in each convolution.
"""

import torch

from . import masks
from .windows import Context


class Encoder(torch.nn.Module):
    """Takes and gives what `CONTRACT.md` says, with NeMo's own code doing the work."""

    def __init__(self, model):
        super().__init__()
        self.encoder = model.encoder
        self.prompt_kernel = model.prompt_kernel
        self.prompts = model.num_prompts
        # Full context, so NeMo's own masks hold only the padding, and `attention_mask` all the rest.
        self.encoder.set_default_att_context_size([-1, -1, -1])
        # Tracing for ONNX leaves every module in the wrapper's mode, and a new module starts out training.
        self.eval()

    def forward(self, mel, mel_length, prompt_id, attention_mask):
        encoder = self.encoder
        nemo_masks = type(encoder)._create_masks

        def with_attention_mask(att_context_size, padding_length, max_audio_length, offset, device):
            pad_mask, att_mask = nemo_masks(encoder, att_context_size, padding_length, max_audio_length, offset, device)
            # NeMo's `att_mask` is true where attention is masked. Not `|`, which Core ML Tools 9.0 doesn't convert.
            return pad_mask, torch.logical_or(att_mask, attention_mask == 0)

        encoder._create_masks = with_attention_mask
        try:
            # `forward` would only add a check of the types and grow the positional encoding past its 5,000 frames.
            encoded, length = encoder.forward_internal(mel, mel_length.long())
        finally:
            del encoder._create_masks
        # As `EncDecRNNTBPEModelWithPrompt.forward` adds the language prompt.
        encoded = encoded.transpose(1, 2)
        prompt = torch.nn.functional.one_hot(prompt_id.long(), self.prompts).to(encoded.dtype)
        prompt = prompt.unsqueeze(1).expand(-1, encoded.shape[1], -1)
        encoded = self.prompt_kernel(torch.cat([encoded, prompt], dim=-1))
        return encoded.transpose(1, 2), length.int()


class FixedWindow(torch.nn.Module):
    """The encoder for one window, with its `attention_mask` baked in, for a runtime that runs only fixed shapes."""

    def __init__(self, encoder: Encoder, attention_mask: torch.Tensor):
        super().__init__()
        self.encoder = encoder
        self.register_buffer("attention_mask", attention_mask)
        self.eval()

    def forward(self, mel, mel_length, prompt_id):
        return self.encoder(mel, mel_length, prompt_id, self.attention_mask)


def example_inputs(mel_frames: int, audio_frames: int | None = None, prompt: int = 0, context: Context | None = None):
    """Inputs for a window of `mel_frames`, the first `audio_frames` of them audio, with `context` the window's, or
    none for the offline pass."""
    mask = masks.for_window(masks.encoder_frames(mel_frames), context)
    return (
        torch.randn(1, 128, mel_frames),
        torch.tensor([mel_frames if audio_frames is None else audio_frames], dtype=torch.int32),
        torch.tensor([prompt], dtype=torch.int32),
        torch.from_numpy(mask),
    )
