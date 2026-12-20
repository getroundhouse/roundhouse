"""Greedy decoding read only from the exported files, the way `CONTRACT.md` describes them, with no NeMo.

The checks decode with this, so a transcript that matches NeMo's shows the files hold all the app needs.
"""

import json
import pathlib

import numpy as np

BLANK = 4095
# NeMo's greedy decoding stops a frame after this many tokens.
MOST_A_FRAME = 10
HIDDEN = 640


def sigmoid(x):
    return 1.0 / (1.0 + np.exp(-x))


class Transducer:
    def __init__(self, path: pathlib.Path):
        from safetensors.numpy import load_file

        t = {name: value.astype(np.float32) for name, value in load_file(str(path)).items()}
        p = "decoder.prediction."
        self.embed = t[p + "embed.weight"]
        self.layers = [
            (
                t[f"{p}dec_rnn.lstm.weight_ih_l{n}"],
                t[f"{p}dec_rnn.lstm.weight_hh_l{n}"],
                t[f"{p}dec_rnn.lstm.bias_ih_l{n}"] + t[f"{p}dec_rnn.lstm.bias_hh_l{n}"],
            )
            for n in range(2)
        ]
        self.enc = (t["joint.enc.weight"], t["joint.enc.bias"])
        self.pred = (t["joint.pred.weight"], t["joint.pred.bias"])
        self.out = (t["joint.joint_net.2.weight"], t["joint.joint_net.2.bias"])

    def start(self):
        """The state before any token, which is the state after the blank, whose embedding is zero."""
        zero = [np.zeros(HIDDEN, np.float32) for _ in range(4)]
        return self.advance(zero, BLANK)

    def advance(self, state, token: int):
        """`state` is each layer's hidden and cell state, in turn. PyTorch orders an LSTM's gates input, forget, cell
        and output."""
        x, new = self.embed[token], []
        for n, (w_ih, w_hh, bias) in enumerate(self.layers):
            h, c = state[2 * n], state[2 * n + 1]
            i, f, g, o = np.split(w_ih @ x + w_hh @ h + bias, 4)
            c = sigmoid(f) * c + sigmoid(i) * np.tanh(g)
            h = sigmoid(o) * np.tanh(c)
            new += [h, c]
            x = h
        return new

    def logits(self, frame: np.ndarray, state) -> np.ndarray:
        """`frame` is one of the encoder's 1,024-value frames."""
        hidden = self.enc[0] @ frame + self.enc[1] + self.pred[0] @ state[2] + self.pred[1]
        return self.out[0] @ np.maximum(hidden, 0) + self.out[1]


class Greedy:
    """Decodes frames as they come, keeping the prediction network's state between calls, as live text does."""

    def __init__(self, transducer: Transducer):
        self.transducer = transducer
        self.state = transducer.start()
        self.tokens: list[int] = []

    def decode(self, frames: np.ndarray) -> None:
        """`frames` is `[1024, n]`."""
        for t in range(frames.shape[1]):
            for _ in range(MOST_A_FRAME):
                token = int(np.argmax(self.transducer.logits(frames[:, t], self.state)))
                if token == BLANK:
                    break
                self.tokens.append(token)
                self.state = self.transducer.advance(self.state, token)


def text(vocabulary: dict[str, str], tokens: list[int]) -> str:
    return "".join(vocabulary[str(t)] for t in tokens).replace("▁", " ").strip()


def read_vocabulary(path: pathlib.Path) -> dict[str, str]:
    return json.loads(path.read_text(encoding="utf-8"))
