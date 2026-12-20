"""The encoder's `attention_mask` input: which of a window's encoder frames each frame may attend to.

This is the reference for the rule that `CONTRACT.md` states, and the app builds the same mask. It's NeMo's
`chunked_limited_with_rc` mask, from `ConformerEncoder._create_masks`, without the padding, which the encoder takes
from `mel_length` itself.
"""

import numpy as np

from .windows import Context

# Each of the encoder's three subsampling convolutions halves the frames, rounding up.
SUBSAMPLING = 8


def encoder_frames(mel_frames: int) -> int:
    """How many encoder frames the encoder makes of `mel_frames` log-mel frames, padding included."""
    return -(-mel_frames // SUBSAMPLING)


def for_window(frames: int, context: Context | None):
    """The mask for a window of `frames` encoder frames with `context`'s sizes, or the offline pass's for none."""
    if context is None:
        return attention_mask(frames)
    return attention_mask(frames, context.left, context.chunk, context.right)


def attention_mask(frames: int, left: int | None = None, chunk: int | None = None, right: int | None = None):
    """The mask for a window of `frames` encoder frames, as int32 `[1, frames, frames]`, 1 where row `i` may attend
    to column `j`.

    With `left`, `chunk` and `right`, frames fall into chunks of `chunk` frames counted from the window's first, and
    a frame attends to every frame in the chunk it's in, `left` frames before the chunk and `right` after it. With none
    of them, as for the offline pass, every frame attends to every other.
    """
    if left is None and chunk is None and right is None:
        return np.ones((1, frames, frames), dtype=np.int32)
    if left is None or chunk is None or right is None or chunk < 1 or left < 0 or right < 0:
        raise ValueError("give all of left, chunk and right, with chunk at least 1, or none of them")
    frame = np.arange(frames)
    chunk_start = frame // chunk * chunk
    first = np.maximum(chunk_start - left, 0)
    last = chunk_start + chunk - 1 + right
    column = frame[None, :]
    visible = (column >= first[:, None]) & (column <= last[:, None])
    return visible.astype(np.int32)[None]
