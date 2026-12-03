# One line installs a hub, and its script checks the download with what each system ships with

**Status:** Decided.
**First recorded:** 2026-12-02, in #3187.

`curl -fsSL https://getroundhouse.dev/hub/install.sh | sh` installs a hub on a machine of its own. The script downloads the newest release's [archive](hub-package.md), checks it, and runs its `roundhouse hub install`, which [keeps a copy for every user](hub-command-on-the-path.md) and ends with a pairing link. Its address says hub, since it installs the hub and not the app.

The script comes from the site, which this repository publishes, and the hub from the bucket releases go to. `hub install` runs as root, so the script runs nothing of the bucket's that the release workflow didn't sign. It can check only with what a machine has before anything of Roundhouse's is on it, and that differs:

- **On Linux, the update feed's signature,** against the key every app and hub is built with, using OpenSSL 3. The archive is the one the feed lists for the newest release, by its SHA-256, as for a hub updating itself.
- **On a Mac, the code's signature.** macOS ships LibreSSL, which can't read the feed's Ed25519 key. So `codesign` checks that the daemon's bundle and `roundhouse` are signed with a Developer ID of the team that signs every release, and notarized. The script names that team by its ID.

## Chosen over

- **Trusting HTTPS alone,** as many install scripts do. Whoever could write to the bucket could run anything as root on every machine a hub is installed on, which the feed's signature prevents for updates.
- **A second signature on each release, in a form a stock Mac can check,** such as the one `ssh-keygen -Y verify` reads. Both systems would check the same way, at the cost of a second key to keep, sign with and replace, to tell a Mac what the code's own signature says.
- **Keeping the team's ID out of the script.** A machine with no app has nothing else to learn it from, and it's no secret: every release's signature shows it.
- **Having a Mac get OpenSSL 3,** as from Homebrew, which a machine set up to run a hub has no other need of.
- **A package,** which [the archive's record](hub-package.md) chose against.

## What it costs

- **Two checks to keep.** Only Linux's is tested by running a whole install, against a stand-in for the bucket. A Mac's passes only a notarized build, so it's tried by hand against a release.
- **Linux needs OpenSSL 3,** and the script says so where it's missing or older.
- **An older release served in place of the newest would pass,** on a first install, on either system. An old feed and an old build are each signed, and a first install has no version to compare them with.
- **A change of signing team changes the script,** and until it does a Mac's install is refused.
