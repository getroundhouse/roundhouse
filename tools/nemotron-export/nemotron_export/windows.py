"""Where the app's live windows fall in a recording, as `crates/model-asr-nemotron/src/windows.rs` places them, so
the checks run the encoder on the windows the app does."""

from dataclasses import dataclass

SAMPLE_RATE = 16_000
# Samples in one of the encoder's frames: 80 ms.
STEP = 1_280
# Samples in one log-mel frame: 10 ms.
HOP = 160
OFFLINE_SAMPLES = 15 * SAMPLE_RATE


@dataclass(frozen=True)
class Context:
    left: int
    chunk: int
    right: int

    @property
    def samples(self) -> int:
        return (self.left + self.chunk + self.right) * STEP

    def __str__(self) -> str:
        return f"{self.left}/{self.chunk}/{self.right}"


def mel_frames(samples: int) -> int:
    return samples // HOP + 1


def window_samples(context: Context | None) -> int:
    """How many samples a live window of `context` holds, or the offline pass for none."""
    return context.samples if context else OFFLINE_SAMPLES


@dataclass(frozen=True)
class Window:
    start: int  # In encoder frames.
    end: int  # In samples.
    last: bool

    def audio(self) -> int:
        return self.end - self.start * STEP


def windows(samples: int, context: Context) -> list[Window]:
    """Every window of a recording of `samples`, heard whole and then finished."""
    found, taken, done = [], 0, False

    def take(end, last):
        nonlocal taken, done
        taken, done = end, last
        start = -(-max(end - context.samples, 0) // STEP)
        found.append(Window(start, end, last))

    def taking():
        return (context.chunk + context.right if taken == 0 else context.chunk) * STEP

    while not done and taken + taking() <= samples:
        take(taken + taking(), False)
    while not done and samples > 0:
        end = min(taken + taking(), samples)
        take(end, end == samples)
    return found


class Decoded:
    """Which of each window's frames are decoded, as `Windows::decode` chooses them."""

    def __init__(self, context: Context):
        self.context = context
        self.through = 0

    def frames(self, window: Window, made_out: int) -> range:
        """`made_out` is where the encoder's frames for the window end, counted from the recording's start."""
        to = made_out - (0 if window.last else self.context.right)
        start = max(self.through, window.start)
        if to <= start:
            return range(start, start)
        self.through = to
        return range(start, to)
