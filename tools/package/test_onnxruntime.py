"""Tests for how the packaging scripts put ONNX Runtime beside the app, with what says where the source of the Eigen
inside it is, and check that a package holds it, with `stage_onnxruntime` and `check_onnxruntime` in vpk.sh, against a
stand-in for tools/onnxruntime-fetch.sh and made-up lists of a package's files.

    python3 -m unittest discover -s tools/package
"""

from __future__ import annotations

import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
FETCH = HERE.parent / "onnxruntime-fetch.sh"
# What tools/onnxruntime-fetch.sh puts in its folder for Windows.
WINDOWS = ["onnxruntime.dll", "LICENSE", "ThirdPartyNotices.txt"]
EIGEN = ["onnxruntime-eigen-s390x-build-werror.patch", "onnxruntime-eigen-s390x-build.patch",
         "onnxruntime-eigen-source.txt"]
SHIPPED = sorted(["onnxruntime-LICENSE.txt", "onnxruntime-ThirdPartyNotices.txt", "onnxruntime.dll", *EIGEN])
APP = "lib/app"


class OnnxRuntime(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.dir = Path(scratch.name)
        self.root, self.fetched, self.bins = self.dir / "root", self.dir / "fetched", self.dir / "bins"
        for folder in (self.root / "tools", self.fetched, self.bins):
            folder.mkdir(parents=True)
        self.asked = self.dir / "asked"
        fetch = self.root / "tools" / "onnxruntime-fetch.sh"
        fetch.write_text(f'#!/bin/sh\necho "$*" > "{self.asked}"\necho "{self.fetched}"\n')
        fetch.chmod(0o755)

    def fetches(self, names: list[str]) -> None:
        """Has the stand-in fetch a folder holding `names`, with the mark the real one leaves when it's done."""
        for name in [*names, ".done"]:
            (self.fetched / name).write_text(name)

    def package(self, held: list[str]) -> subprocess.CompletedProcess[str]:
        """Stages ONNX Runtime for win-arm64, as package-windows.sh does, then checks a package holding `held`."""
        script = ('HERE=$1; source "$HERE/vpk.sh"; ROOT=$2; stage_onnxruntime "$3" win-arm64 onnxruntime.dll; '
                  'check_onnxruntime Roundhouse-full.nupkg "$4" "$(cat)"')
        return subprocess.run(["bash", "-c", script, "-", str(HERE), str(self.root), str(self.bins), APP],
                              input="\n".join(held), capture_output=True, text=True)

    def test_the_library_goes_beside_the_app_with_its_notices_named_for_it_and_eigen_s_source(self) -> None:
        self.fetches(WINDOWS)

        ran = self.package([f"{APP}/roundhouse-desktop.exe", *(f"{APP}/{name}" for name in SHIPPED)])

        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(self.asked.read_text().strip(), "win-arm64")
        self.assertEqual(sorted(path.name for path in self.bins.iterdir()), SHIPPED)
        self.assertEqual((self.bins / "onnxruntime-LICENSE.txt").read_text(), "LICENSE")
        for name in EIGEN:
            self.assertEqual((self.bins / name).read_bytes(), (HERE / "onnxruntime" / name).read_bytes())

    def test_a_package_without_each_of_its_files_beside_the_app_is_refused(self) -> None:
        without = {name: [f"{APP}/{other}" for other in SHIPPED if other != name] for name in SHIPPED}
        cases = [
            *without.items(),
            # In the package, but not where the app looks for it.
            ("onnxruntime.dll", [*without["onnxruntime.dll"], "lib/onnxruntime.dll"]),
        ]
        self.fetches(WINDOWS)
        for missing, held in cases:
            with self.subTest(missing=missing, held=held):
                ran = self.package([f"{APP}/roundhouse-desktop.exe", *held])

                self.assertNotEqual(ran.returncode, 0)
                self.assertIn(f"doesn't hold ONNX Runtime's {missing} in {APP}", ran.stderr)

    def test_a_build_without_the_library_is_refused_before_packaging(self) -> None:
        self.fetches(["LICENSE", "ThirdPartyNotices.txt"])

        ran = self.package([])

        self.assertNotEqual(ran.returncode, 0)
        self.assertIn("ONNX Runtime for win-arm64 has no onnxruntime.dll", ran.stderr)
        self.assertEqual(list(self.bins.iterdir()), [])

    def test_the_fetch_refuses_a_runtime_it_has_no_build_for_without_downloading(self) -> None:
        ran = subprocess.run([str(FETCH), "linux-riscv64"], capture_output=True, text=True,
                             env={"PATH": "/usr/bin:/bin", "HOME": str(self.dir)})

        self.assertEqual(ran.returncode, 1)
        self.assertIn("no ONNX Runtime build for linux-riscv64", ran.stderr)
        self.assertFalse((self.dir / ".cache").exists() or (self.dir / "Library").exists())


if __name__ == "__main__":
    unittest.main()
