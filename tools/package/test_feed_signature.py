"""Tests for feed-signature.sh, against the feed and the record `crates/update-feed` reads in its tests, which are
signed with a throwaway key.

    python3 -m unittest discover -s tools/package

Needs OpenSSL 3, as feed-signature.sh does, and fails without it.
"""

from __future__ import annotations

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
FIXTURE = HERE.parent.parent / "crates" / "update-feed" / "fixture"
THROWAWAY_KEY = FIXTURE / "throwaway-key.pem"
THROWAWAY_PUBLIC = (FIXTURE / "throwaway-key.pub").read_text().strip()
FEED = "releases.macos-arm64.json"
RECORD = "Roundhouse-0.1.1-macos-arm64-hub.json"


def feed_signature(*args: str) -> str:
    """Runs feed-signature.sh, and returns what it printed."""
    return subprocess.run([str(HERE / "feed-signature.sh"), *args], capture_output=True, text=True,
                          check=True).stdout.strip()


class Signature(unittest.TestCase):
    def test_the_fixture_s_public_key_is_its_private_key_s_as_the_app_holds_one(self) -> None:
        self.assertEqual(feed_signature("public", str(THROWAWAY_KEY)), THROWAWAY_PUBLIC)

    def test_openssl_signs_the_fixture_s_feed_and_record_as_the_app_and_a_hub_expect(self) -> None:
        """Ed25519 signs the same bytes the same way every time, so signing again gives the committed signature, which
        `crates/update-feed` and `tools/publish` check each file against."""
        for name in (FEED, RECORD):
            with self.subTest(name), tempfile.TemporaryDirectory() as work:
                feed_signature("verify", str(FIXTURE / name), THROWAWAY_PUBLIC)
                signed = Path(work) / name
                shutil.copyfile(FIXTURE / name, signed)

                feed_signature("sign", str(signed), str(THROWAWAY_KEY), THROWAWAY_PUBLIC)

                self.assertEqual(Path(f"{signed}.sig").read_bytes(), (FIXTURE / f"{name}.sig").read_bytes())

    def test_a_changed_feed_or_another_key_fails_to_verify(self) -> None:
        with tempfile.TemporaryDirectory() as work:
            feed = Path(work) / FEED
            feed.write_bytes((FIXTURE / FEED).read_bytes() + b" ")
            shutil.copyfile(FIXTURE / f"{FEED}.sig", Path(f"{feed}.sig"))
            with self.assertRaises(subprocess.CalledProcessError):
                feed_signature("verify", str(feed), THROWAWAY_PUBLIC)

            private = Path(work) / "feed.pem"
            subprocess.run([feed_signature("openssl"), "genpkey", "-algorithm", "ed25519", "-out", str(private)],
                           check=True)
            with self.assertRaises(subprocess.CalledProcessError):
                feed_signature("verify", str(FIXTURE / FEED), feed_signature("public", str(private)))


if __name__ == "__main__":
    unittest.main()
