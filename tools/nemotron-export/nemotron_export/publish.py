"""Uploads what the app downloads from an export to the export's Hugging Face repository, as one revision."""

import hashlib
import pathlib
import string

from . import checkpoint, coreml_target, onnx_target, shared
from .export import CONTRACT

# What Windows and Linux download, at the paths the export writes them to. Apple's systems share all but the encoder.
ONNX = [shared.VOCABULARY, shared.TRANSDUCER, onnx_target.FILES["int8"]]
# The folder of Apple's encoder, uploaded file by file, as Hugging Face holds no folders.
CORE_ML = coreml_target.FILES["int8"]
# A copy passed on carries the licence's text and NVIDIA's notice, which NVIDIA's `LICENSE.md` holds together.
LICENSE = "LICENSE.md"
NOTICE = "Copyright (c) 2026 NVIDIA CORPORATION & AFFILIATES. All rights reserved."
CARD = pathlib.Path(__file__).resolve().parent / "card.md"


def publish(out: pathlib.Path, repository: str, replace: list[str]) -> None:
    from huggingface_hub import CommitOperationAdd, HfApi, hf_hub_download

    api = HfApi()
    downloaded = ONNX + sorted(path.relative_to(out).as_posix() for path in (out / CORE_ML).rglob("*") if path.is_file())
    refuse_changes(api, repository, out, downloaded, replace)
    licence = pathlib.Path(hf_hub_download(checkpoint.REPOSITORY, LICENSE, revision=checkpoint.REVISION))
    if NOTICE not in licence.read_text(encoding="utf-8"):
        raise SystemExit(f"{checkpoint.REPOSITORY}'s {LICENSE} at {checkpoint.REVISION} doesn't hold NVIDIA's notice")
    card = string.Template(CARD.read_text(encoding="utf-8")).substitute(
        checkpoint=checkpoint.REPOSITORY, revision=checkpoint.REVISION, notice=NOTICE
    )
    operations = [CommitOperationAdd(path, out / path) for path in downloaded] + [
        # The tool's, rather than the export's copy, which may be older words for the same files.
        CommitOperationAdd("CONTRACT.md", CONTRACT),
        CommitOperationAdd(LICENSE, licence),
        CommitOperationAdd("README.md", card.encode("utf-8")),
    ]
    commit = api.create_commit(
        repository,
        operations,
        commit_message=f"Export {checkpoint.REPOSITORY} at {checkpoint.REVISION}",
    )
    print(f"{repository} at revision {commit.oid}")
    for path in downloaded:
        print(f"{path}  {(out / path).stat().st_size} bytes  SHA-256 {sha256(out / path)}")


def refuse_changes(api, repository: str, out: pathlib.Path, downloaded: list[str], replace: list[str]) -> None:
    """Stops if a file the app downloads is in the repository's head with other bytes, unless `replace` names it.

    A pinned revision never changes, but the app's pins move to the revision this makes, together, so a file changed
    without anyone asking would reach every platform that downloads it, such as Windows and Linux when only Apple's
    encoder was meant to change.
    """
    if unknown := sorted(set(replace) - set(downloaded)):
        raise SystemExit(f"--replace names what isn't uploaded: {', '.join(unknown)}")
    there = {sibling.rfilename: sibling for sibling in api.model_info(repository, files_metadata=True).siblings}
    changed = [path for path in downloaded if path in there and not same(out / path, there[path])]
    if refused := [path for path in changed if path not in replace]:
        raise SystemExit(
            f"These would change from {repository}'s head, so name each with --replace if that's meant: "
            + ", ".join(refused)
        )


def same(path: pathlib.Path, sibling) -> bool:
    """Whether `path` holds the bytes of a file in the repository: its SHA-256 for one in Git LFS, else its Git blob."""
    if sibling.lfs is not None:
        return sha256(path) == sibling.lfs.sha256
    data = path.read_bytes()
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest() == sibling.blob_id


def sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        while block := file.read(1 << 20):
            digest.update(block)
    return digest.hexdigest()
