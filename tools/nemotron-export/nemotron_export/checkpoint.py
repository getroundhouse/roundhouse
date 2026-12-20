"""NVIDIA's checkpoint, downloaded at a pinned revision and loaded with NeMo."""

import hashlib
import os
import pathlib
import shutil
import urllib.request

REPOSITORY = "nvidia/nemotron-labs-unified-asr-0.6b"
# renovate: datasource=git-refs depName=nemotron-labs-unified-asr-0.6b packageName=https://huggingface.co/nvidia/nemotron-labs-unified-asr-0.6b branch=main
REVISION = "023ce907267a09a308a5cb69239447cb3d0c1597"
FILE = "nemotron-labs-unified-asr-0.6b.nemo"
SHA256 = "1718cc1b44fb8597b2356328d706a8d89f31c389ca6f2256c2e3f743c0246936"

# Outside the repository, since the checkpoint and the exports are gigabytes.
CACHE = pathlib.Path(
    os.environ.get("NEMOTRON_EXPORT_CACHE", pathlib.Path.home() / "Library/Caches/roundhouse-nemotron-export")
)


def download(cache: pathlib.Path = CACHE) -> pathlib.Path:
    """The checkpoint's path, downloading it first unless it's already there."""
    path = cache / "checkpoint" / FILE
    if path.exists():
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    url = f"https://huggingface.co/{REPOSITORY}/resolve/{REVISION}/{FILE}"
    partial = path.with_suffix(".part")
    digest = hashlib.sha256()
    print(f"downloading {url}")
    with urllib.request.urlopen(url) as response, open(partial, "wb") as out:
        while block := response.read(1 << 20):
            digest.update(block)
            out.write(block)
    if digest.hexdigest() != SHA256:
        partial.unlink()
        raise SystemExit(f"{FILE} at {REVISION} isn't the file pinned here: its SHA-256 is {digest.hexdigest()}")
    shutil.move(partial, path)
    return path


def load(path: pathlib.Path):
    """NeMo's model, in evaluation mode, on the CPU, with features made as for inference."""
    import nemo.collections.asr as nemo_asr

    model = nemo_asr.models.ASRModel.restore_from(str(path), map_location="cpu")
    model.eval()
    # As NeMo's streaming script sets them: no noise added to the audio, and no padding of the features.
    model.preprocessor.featurizer.dither = 0.0
    model.preprocessor.featurizer.pad_to = 0
    return model
