"""The files every platform downloads: the vocabulary, and the prediction and joint networks' weights."""

import json
import pathlib

VOCABULARY = "vocab.json"
TRANSDUCER = "transducer.safetensors"
# The prediction network's and the joint network's tensors, under the names NeMo's model gives them.
TRANSDUCER_PREFIXES = ("decoder.", "joint.")


def write_vocabulary(model, path: pathlib.Path) -> None:
    """Each token's number, as a string, to its SentencePiece piece, written as today's Core ML copy has it."""
    pieces = model.tokenizer.tokenizer
    vocabulary = {str(i): pieces.id_to_piece(i) for i in range(pieces.get_piece_size())}
    path.write_text(json.dumps(vocabulary, ensure_ascii=False, indent=0), encoding="utf-8")


def write_transducer(model, path: pathlib.Path, dtype: str) -> None:
    """NeMo's tensors as they are, but for `dtype`, which is "float16" or "float32"."""
    import torch
    from safetensors.torch import save_file

    tensors = {
        name: tensor.detach().to(getattr(torch, dtype)).contiguous()
        for name, tensor in model.state_dict().items()
        if name.startswith(TRANSDUCER_PREFIXES)
    }
    save_file(tensors, str(path), metadata={"format": "pt"})
