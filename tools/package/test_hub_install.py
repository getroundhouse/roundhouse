"""Tests for site/hub/install.sh, the script that installs a hub, run as `curl … | sh` runs it, against a directory
standing in for the bucket, served over HTTP, and stand-ins for the hub's build and for `sudo`, `id` and `uname`.

    python3 -m unittest discover -s tools/package

Needs OpenSSL 3, as feed-signature.sh does, and fails without it. What a Mac checks, the signature of a build Apple
notarized, has no stand-in, so only that a Mac refuses a build without one is tested, and only on a Mac.
"""

from __future__ import annotations

import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tarfile
import time
import unittest
from pathlib import Path

import publish
from test_publish import HERE, Bucket, feed_signature, hub_name, make_key

REPO = HERE.parent.parent
SCRIPT = REPO / "site" / "hub" / "install.sh"
PUBLISHED = {name: (REPO / "crates" / "update-feed" / f"update-feed.{name}").read_text().strip()
             for name in ("url", "key")}
RAN = "ran: "
NO_TERMINAL = "with no terminal to open"


def stand_in(directory: Path, name: str, script: str) -> None:
    """A program on the script's PATH, in place of the machine's."""
    program = directory / name
    program.write_text(f"#!/bin/sh\n{script}\n")
    program.chmod(0o755)


def archive(files: dict[str, str]) -> bytes:
    """A hub's archive holding `files`, each a program."""
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as tar:
        for name, content in files.items():
            entry = tarfile.TarInfo(name)
            entry.mode, entry.size = 0o755, len(content.encode())
            tar.addfile(entry, io.BytesIO(content.encode()))
    return data.getvalue()


def hub(says: str) -> bytes:
    """The archive of a hub whose `roundhouse` says `says`, what it was run with, and that it had no terminal to open,
    where it had none. Where a test names a file in `WAITS`, it makes that and waits to be stopped, as an install
    still at work."""
    roundhouse = (f'#!/bin/sh\necho "{says} {RAN}$*"\n(: < /dev/tty) 2> /dev/null || echo "{NO_TERMINAL}"\n'
                  '[ -z "${WAITS:-}" ] || { : > "$WAITS"; exec sleep 30; }\n')
    daemon = "Roundhouse Hub.app/Contents/MacOS/Roundhouse Hub" if publish.CHANNEL == "macos-arm64" else "roundhoused"
    return archive({"roundhouse": roundhouse, daemon: "#!/bin/sh\n"})


class Published(unittest.TestCase):
    def test_the_script_s_key_and_address_are_the_ones_apps_and_hubs_are_built_with(self) -> None:
        script = SCRIPT.read_text()

        self.assertIn(f"\nreleases={PUBLISHED['url']}\n", script)
        self.assertIn(f"\nkey={PUBLISHED['key']}\n", script)


class HubInstall(Bucket):
    def setUp(self) -> None:
        super().setUp()
        publish.use_channel("linux-amd64")
        self.addCleanup(publish.use_channel, "macos-arm64")
        self.bin, self.tmp = self.dir / "bin", self.dir / "tmp"
        self.bin.mkdir()
        self.tmp.mkdir()
        # By its path, since feed-signature.sh names one that's on the PATH as it's typed.
        (self.bin / "openssl").symlink_to(shutil.which(feed_signature("openssl")))
        stand_in(self.bin, "sudo", 'echo "sudo ran it"\nexec "$@"')
        self.machine("Linux", "x86_64")
        self.user(501)
        # The script as it's published, but for where it downloads from and the key it trusts.
        script = SCRIPT.read_text()
        for name, here in (("url", self.serve()), ("key", self.key)):
            self.assertEqual(script.count(PUBLISHED[name]), 1, name)
            script = script.replace(PUBLISHED[name], here)
        self.script = self.dir / "install.sh"
        self.script.write_text(script)

    def machine(self, system: str, processor: str) -> None:
        """What `uname` says this machine is. It also says that it was asked, which is the first thing the script
        does."""
        stand_in(self.bin, "uname", f': > "{self.dir}/asked"\ncase $1 in -s) echo {system} ;; -m) echo {processor} ;; '
                                    "esac")

    def user(self, uid: int) -> None:
        stand_in(self.bin, "id", f"echo {uid}")

    def pack(self, work: Path, version: str) -> None:
        """As packaging does, with an archive of the hub that unpacks."""
        super().pack(work, version)
        (work / "releases" / hub_name(version)).write_bytes(hub(f"the hub of {version}"))

    def start(self, *typed: str, script: Path | None = None, **environment: str) -> subprocess.Popen:
        """The script, read from a pipe with `typed` after `sh -s --`, in a process group of its own."""
        with open(script or self.script, "rb") as piped:
            return subprocess.Popen(
                ["sh", "-s", "--", *typed], stdin=piped, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                env={"PATH": f"{self.bin}:/usr/bin:/bin", "TMPDIR": str(self.tmp), **environment},
                start_new_session=True)

    def run_it(self, *typed: str, script: Path | None = None) -> tuple[int, str, str]:
        running = self.start(*typed, script=script)
        said, errors = running.communicate(timeout=60)
        return running.returncode, said, errors

    def assert_refused(self, why: str) -> None:
        status, said, errors = self.run_it()

        self.assertNotEqual(status, 0, said + errors)
        self.assertIn(why, errors)
        self.assertNotIn(RAN, said + errors)
        self.assertEqual(list(self.tmp.iterdir()), [])

    def test_it_installs_the_newest_hub_its_machine_s_feed_lists_with_what_was_typed(self) -> None:
        """Newest by number, which 0.1.10 is and by its letters isn't. Each processor has a feed of its own."""
        for version in ("0.1.9", "0.1.10"):
            self.release(version)
        publish.use_channel("linux-arm64")
        self.release("0.1.9")

        for processor, version in (("x86_64", "0.1.10"), ("aarch64", "0.1.9"), ("arm64", "0.1.9")):
            with self.subTest(processor):
                self.machine("Linux", processor)

                status, said, errors = self.run_it("--user", "agent")

                self.assertEqual((status, errors), (0, ""), said)
                self.assertIn(f"sudo ran it\nthe hub of {version} {RAN}hub install --user agent\n", said)
                self.assertEqual(list(self.tmp.iterdir()), [])

    def test_root_installs_it_with_no_sudo_and_no_terminal(self) -> None:
        """As a script runs it with nobody there. Every test here runs it in a session with no terminal, and this is
        the one that would say if that stopped being so."""
        self.release("0.1.1")
        self.user(0)

        status, said, errors = self.run_it("--user", "agent")

        self.assertEqual((status, errors), (0, ""), said)
        self.assertIn(f"the hub of 0.1.1 {RAN}hub install --user agent\n{NO_TERMINAL}\n", said)
        self.assertNotIn("sudo", said)

    def test_it_ends_as_the_install_did_or_as_a_sudo_that_wouldnt_run_it(self) -> None:
        """A `sudo` that would ask for a password refuses where there's no terminal to ask at, and the hub isn't run
        without it."""
        self.release("0.1.1")
        (self.bucket / hub_name("0.1.1")).write_bytes(archive({"roundhouse": "#!/bin/sh\nexit 7\n"}))
        self.sign_what_the_bucket_holds()

        for sudo, ends_with in (('exec "$@"', 7), ("exit 3", 3)):
            with self.subTest(sudo):
                stand_in(self.bin, "sudo", sudo)

                status, _, _ = self.run_it()

                self.assertEqual(status, ends_with)
                self.assertEqual(list(self.tmp.iterdir()), [])

    def sign_what_the_bucket_holds(self, private: Path | None = None, key: str | None = None) -> None:
        """Lists the newest hub as the archive now in the bucket, as whoever could write there would, and signs the
        feed, with the releases' key unless it's given another."""
        feed = self.bucket / publish.FEED
        listed = json.loads(feed.read_bytes())
        newest = max(listed["Assets"], key=lambda asset: [int(part) for part in asset["Version"].split(".")])
        newest[publish.HUB] = publish.described(self.bucket / newest[publish.HUB]["FileName"])
        feed.write_text(json.dumps(listed, separators=(",", ":")))
        subprocess.run([str(HERE / "feed-signature.sh"), "sign", str(feed), str(private or self.private),
                        key or self.key], check=True, capture_output=True)

    def test_a_feed_or_a_hub_that_isnt_what_the_release_signed_is_refused_and_nothing_of_it_runs(self) -> None:
        def another_hub() -> None:
            (self.bucket / hub_name("0.1.2")).write_bytes(hub("someone else's hub"))

        def a_feed_listing_it() -> None:
            another_hub()
            signature = (self.bucket / (publish.FEED + ".sig")).read_bytes()
            self.sign_what_the_bucket_holds()
            (self.bucket / (publish.FEED + ".sig")).write_bytes(signature)

        def a_feed_listing_it_signed_with_another_key() -> None:
            another_hub()
            private, _ = make_key(self.dir)
            self.sign_what_the_bucket_holds(private, feed_signature("public", str(private)))

        def no_signature() -> None:
            a_feed_listing_it()
            (self.bucket / (publish.FEED + ".sig")).write_bytes(b"")

        self.release("0.1.1")
        self.release("0.1.2")
        published = {path: path.read_bytes() for path in self.bucket.iterdir() if path.is_file()}
        unsigned = "isn't signed with Roundhouse's key"
        for change, why in ((another_hub, "isn't the file the update feed lists"),
                            (a_feed_listing_it, unsigned), (a_feed_listing_it_signed_with_another_key, unsigned),
                            (no_signature, unsigned)):
            with self.subTest(change.__name__):
                for file, content in published.items():
                    file.write_bytes(content)

                change()

                self.assert_refused(why)

    def test_an_openssl_that_cant_check_the_signature_is_named_and_nothing_is_taken_on_its_word(self) -> None:
        """Even one that would say every signature is good."""
        self.release("0.1.1")
        for version in ("OpenSSL 1.1.1w  11 Sep 2023", "LibreSSL 3.3.6"):
            with self.subTest(version):
                (self.bin / "openssl").unlink()
                stand_in(self.bin, "openssl", f'[ "$1" != version ] || echo "{version}"')

                self.assert_refused(f"takes OpenSSL 3 or newer, and this machine's is: {version}")

    def test_a_machine_no_hub_is_published_for_is_told_so(self) -> None:
        self.release("0.1.1")
        for system, processor in (("Darwin", "x86_64"), ("Linux", "riscv64"), ("FreeBSD", "amd64")):
            with self.subTest(system=system, processor=processor):
                self.machine(system, processor)

                self.assert_refused(f"this is {system} on {processor}")

    def test_a_download_of_the_script_that_s_cut_short_anywhere_runs_nothing(self) -> None:
        """A shell runs what it has read of a script as it reads the rest."""
        self.release("0.1.1")
        script = self.script.read_bytes()
        cut = self.dir / "cut.sh"
        lines = [at + 1 for at, byte in enumerate(script) if byte == ord("\n")]
        asked = self.dir / "asked"

        for length in sorted({*lines[:-1], *range(lines[-2], len(script) - 1)}):
            cut.write_bytes(script[:length])

            _, said, _ = self.run_it(script=cut)

            self.assertEqual((said, asked.exists()), ("", False), script[:length][-60:])
        cut.write_bytes(script)
        self.assertIn(RAN, self.run_it(script=cut)[1])

    def test_ctrl_c_while_it_installs_ends_it_and_leaves_nothing_behind(self) -> None:
        """Ctrl-C reaches all a terminal is running, so the script and the install it waits on."""
        self.release("0.1.1")
        waits = self.dir / "waits"

        running = self.start(WAITS=str(waits))
        deadline = time.monotonic() + 30
        while not waits.exists() and running.poll() is None and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertTrue(waits.exists(), "the install never started")
        os.killpg(running.pid, signal.SIGINT)
        said, _ = running.communicate(timeout=30)

        self.assertIn(RAN, said)
        self.assertEqual(running.returncode, 1)
        self.assertEqual(list(self.tmp.iterdir()), [])

    @unittest.skipUnless(sys.platform == "darwin", "codesign is a Mac's")
    def test_on_a_mac_a_hub_that_isnt_signed_is_refused_and_nothing_of_it_runs(self) -> None:
        publish.use_channel("macos-arm64")
        self.release("0.1.1")
        self.machine("Darwin", "arm64")

        self.assert_refused("isn't signed by Roundhouse's team and notarized by Apple")


if __name__ == "__main__":
    unittest.main()
