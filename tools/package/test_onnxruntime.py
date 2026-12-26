"""The ONNX Runtime the app ships, the export checks and the source notice describes."""

import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

FETCH = Path(__file__).resolve().parent.parent / "onnxruntime-fetch.sh"


class OnnxRuntime(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.dir = Path(scratch.name)

    def test_the_export_and_eigen_notice_match_the_runtime_we_ship(self) -> None:
        version = next(line.split("=")[1] for line in FETCH.read_text().splitlines()
                       if line.startswith("ONNXRUNTIME_VERSION="))
        project = tomllib.loads((FETCH.parent / "nemotron-export/pyproject.toml").read_text())
        self.assertIn(f"onnxruntime=={version}", project["project"]["dependencies"])
        notice = FETCH.parent / "package/onnxruntime/onnxruntime-eigen-source.txt"
        text = notice.read_text()
        self.assertIn(f"ONNX Runtime {version} ", text)
        named = {line.strip() for line in text.splitlines() if line.endswith(".patch")}
        self.assertEqual(named, {path.name for path in notice.parent.glob("*.patch")})

    def test_the_fetch_refuses_a_runtime_it_has_no_build_for_without_downloading(self) -> None:
        ran = subprocess.run([str(FETCH), "linux-riscv64"], capture_output=True, text=True,
                             env={"PATH": "/usr/bin:/bin", "HOME": str(self.dir)})

        self.assertEqual(ran.returncode, 1)
        self.assertIn("no ONNX Runtime build for linux-riscv64", ran.stderr)
        self.assertFalse((self.dir / ".cache").exists() or (self.dir / "Library").exists())


if __name__ == "__main__":
    unittest.main()
