"""Tests for mac_tests.py, the rule that picks the tests the Mac job runs, against a made-up crate.

    python3 -m unittest discover -s tools/ci
"""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from mac_tests import filterset, selection

MAC = '#[cfg(target_os = "macos")]\nfn mac() {}\n'
SAME = "fn everywhere() {}\n"


class Crate:
    """A crate's files in a temporary folder, and the targets `cargo metadata` would list for it."""

    def __init__(self, root: Path, files: dict[str, str], targets: list[tuple[str, str, str]]):
        for path, text in files.items():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_text(text)
        self.package = {
            "name": "hub",
            "targets": [{"name": name, "kind": [kind], "src_path": str(root / src)} for kind, name, src in targets],
        }


class Selection(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = tempfile.TemporaryDirectory()
        self.root = Path(self.folder.name)

    def tearDown(self) -> None:
        self.folder.cleanup()

    def chosen(self, files: dict[str, str], targets: list[tuple[str, str, str]]) -> dict[str, set[str]]:
        chosen = selection([Crate(self.root, files, targets).package])
        chosen.pop("desktop::ui")
        return chosen

    def test_a_file_that_differs_takes_in_its_folder_and_not_the_rest(self) -> None:
        chosen = self.chosen(
            {
                "src/lib.rs": SAME,
                "src/watch/mod.rs": SAME,
                "src/watch/system.rs": MAC,
                "src/watch/tests.rs": SAME,
                "src/other.rs": SAME,
            },
            [("lib", "hub", "src/lib.rs")],
        )
        self.assertEqual(chosen, {"hub": {"watch"}})

    def test_a_file_at_a_targets_root_takes_in_the_whole_target(self) -> None:
        for root_file in ("src/lib.rs", "src/dock.rs"):
            with self.subTest(root_file):
                files = {"src/lib.rs": SAME, "src/dock.rs": SAME}
                files[root_file] = MAC
                self.assertEqual(self.chosen(files, [("lib", "hub", "src/lib.rs")]), {"hub": {""}})

    def test_each_file_counts_for_the_target_it_belongs_to(self) -> None:
        chosen = self.chosen(
            {
                "src/lib.rs": SAME,
                "src/bin/tool/main.rs": SAME,
                "src/bin/tool/helper.rs": MAC,
                "src/bin/other.rs": MAC,
                "tests/e2e/main.rs": SAME,
                "tests/e2e/awake/mod.rs": MAC,
            },
            [
                ("lib", "hub", "src/lib.rs"),
                ("bin", "tool", "src/bin/tool/main.rs"),
                ("bin", "other", "src/bin/other.rs"),
                ("test", "e2e", "tests/e2e/main.rs"),
            ],
        )
        self.assertEqual(chosen, {"hub::bin/tool": {""}, "hub::bin/other": {""}, "hub::e2e": {"awake"}})

    def test_code_that_is_the_same_on_every_unix_doesnt_count(self) -> None:
        chosen = self.chosen(
            {"src/lib.rs": SAME, "src/process/unix.rs": "#[cfg(unix)]\nfn spawn() {}\n"},
            [("lib", "hub", "src/lib.rs")],
        )
        self.assertEqual(chosen, {})


class Filterset(unittest.TestCase):
    def test_a_module_inside_another_chosen_one_is_left_to_it(self) -> None:
        self.assertEqual(
            filterset({"desktop::ui": {""}, "hub": {"watch", "watch::system", "updates"}}),
            "binary_id(=desktop::ui) | (binary_id(=hub) & test(/^(updates|watch)::/))",
        )


if __name__ == "__main__":
    unittest.main()
