"""The fetch script must reject unknown platforms before attempting a download."""

import subprocess
import tempfile
import unittest
from pathlib import Path

FETCH = Path(__file__).resolve().parent.parent / "onnxruntime-fetch.sh"


class OnnxRuntime(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.dir = Path(scratch.name)

    def test_the_fetch_refuses_a_runtime_it_has_no_build_for_without_downloading(self) -> None:
        ran = subprocess.run([str(FETCH), "linux-riscv64"], capture_output=True, text=True,
                             env={"PATH": "/usr/bin:/bin", "HOME": str(self.dir)})

        self.assertEqual(ran.returncode, 1)
        self.assertIn("no ONNX Runtime build for linux-riscv64", ran.stderr)
        self.assertFalse((self.dir / ".cache").exists() or (self.dir / "Library").exists())


if __name__ == "__main__":
    unittest.main()
