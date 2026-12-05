"""Prints the nextest filter for the tests the Mac job runs: those near code that compiles differently on a Mac.

Linux CI runs every test, so the Mac runs only what can come out differently there. A file whose code has a `cfg`
naming macOS, iOS, Apple or Linux compiles differently on a Mac, and takes in every test in its folder and below it,
since the folder's other files, such as its `tests.rs`, test it through the module the folder is. A file at a target's
root, such as `src/lib.rs`, `src/dock.rs` or a test binary's `main.rs`, takes in the whole target. Every desktop UI
test runs too, since the app's windows are drawn by the Mac's own code throughout.

    cargo nextest run --profile mac --workspace -E "$(python3 tools/ci/mac_tests.py)"
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

# A `cfg` that's true on a Mac and false on Linux, or the other way round. `unix` is both, so it isn't here.
DIFFERS = re.compile(r'target_os\s*=\s*"(macos|ios|linux)"|target_vendor\s*=\s*"apple"')

# Test binaries that run whole, as nextest names them.
WHOLE = ["desktop::ui"]

TESTED_KINDS = {"lib", "proc-macro", "bin", "test"}


def binary_id(package: str, target: dict) -> str:
    """The name nextest gives a target's test binary."""
    if "test" in target["kind"]:
        return f"{package}::{target['name']}"
    if "bin" in target["kind"]:
        return f"{package}::bin/{target['name']}"
    return package


def module_folder(src: Path) -> Path:
    """The folder a target's modules are in: beside its root file, or in a folder named for it."""
    if src.name in ("lib.rs", "main.rs", "mod.rs"):
        return src.parent
    return src.parent / src.stem


def selection(packages: list[dict]) -> dict[str, set[str]]:
    """For each test binary, the module paths whose tests run on the Mac, where "" is all of them."""
    targets = []  # (binary id, root file, module folder)
    for package in packages:
        for target in package["targets"]:
            if TESTED_KINDS & set(target["kind"]):
                src = Path(target["src_path"])
                targets.append((binary_id(package["name"], target), src, module_folder(src)))
    roots = {src for _, src, _ in targets}

    chosen: dict[str, set[str]] = {binary: {""} for binary in WHOLE}
    for binary, src, folder in targets:
        files = [src]
        for directory, _, names in os.walk(folder):
            files += [Path(directory) / name for name in names if name.endswith(".rs")]
        for file in files:
            # Another target's root, or a file in its folder, belongs to that target.
            if file != src and (file in roots or owner(file, targets) != folder):
                continue
            if not DIFFERS.search(file.read_text(errors="replace")):
                continue
            module = "" if file == src else "::".join(file.parent.relative_to(folder).parts)
            chosen.setdefault(binary, set()).add(module)
    return chosen


def owner(file: Path, targets: list) -> Path:
    """The module folder that holds a file most closely, which is the target it belongs to."""
    return max((folder for _, _, folder in targets if folder in file.parents), key=lambda f: len(f.parts))


def filterset(chosen: dict[str, set[str]]) -> str:
    """The chosen tests as one nextest filter."""
    terms = []
    for binary in sorted(chosen):
        modules = chosen[binary]
        if "" in modules:
            terms.append(f"binary_id(={binary})")
            continue
        # A module that's inside another chosen one is already in it.
        kept = sorted(m for m in modules if not any(m.startswith(other + "::") for other in modules))
        terms.append(f"(binary_id(={binary}) & test(/^({'|'.join(kept)})::/))")
    return " | ".join(terms)


def main() -> None:
    metadata = json.loads(
        subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"])
    )
    print(filterset(selection(metadata["packages"])))


if __name__ == "__main__":
    sys.exit(main())
