"""Uploads what Windows and Linux download from an export to the export's Hugging Face repository, as one revision."""

import hashlib
import pathlib
import string

from . import checkpoint, onnx_target, shared
from .export import CONTRACT

# What the app downloads, at the paths the export writes them to, so a Core ML encoder can go beside the ONNX one.
DOWNLOADED = [shared.VOCABULARY, shared.TRANSDUCER, onnx_target.FILES["int8"]]
# A copy passed on carries the licence's text and NVIDIA's notice, which NVIDIA's `LICENSE.md` holds together.
LICENSE = "LICENSE.md"
NOTICE = "Copyright (c) 2026 NVIDIA CORPORATION & AFFILIATES. All rights reserved."
CARD = pathlib.Path(__file__).resolve().parent / "card.md"


def publish(out: pathlib.Path, repository: str) -> None:
    from huggingface_hub import CommitOperationAdd, HfApi, hf_hub_download

    licence = pathlib.Path(hf_hub_download(checkpoint.REPOSITORY, LICENSE, revision=checkpoint.REVISION))
    if NOTICE not in licence.read_text(encoding="utf-8"):
        raise SystemExit(f"{checkpoint.REPOSITORY}'s {LICENSE} at {checkpoint.REVISION} doesn't hold NVIDIA's notice")
    card = string.Template(CARD.read_text(encoding="utf-8")).substitute(
        checkpoint=checkpoint.REPOSITORY, revision=checkpoint.REVISION, notice=NOTICE
    )
    operations = [CommitOperationAdd(path, out / path) for path in DOWNLOADED] + [
        # The tool's, rather than the export's copy, which may be older words for the same files.
        CommitOperationAdd("CONTRACT.md", CONTRACT),
        CommitOperationAdd(LICENSE, licence),
        CommitOperationAdd("README.md", card.encode("utf-8")),
    ]
    commit = HfApi().create_commit(
        repository,
        operations,
        commit_message=f"Export {checkpoint.REPOSITORY} at {checkpoint.REVISION}",
    )
    print(f"{repository} at revision {commit.oid}")
    for path in DOWNLOADED:
        print(f"{path}  {(out / path).stat().st_size} bytes  SHA-256 {sha256(out / path)}")


def sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        while block := file.read(1 << 20):
            digest.update(block)
    return digest.hexdigest()
