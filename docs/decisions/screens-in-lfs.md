# The spec's screens are in Git LFS

**Status:** Decided, and built. The history was rewritten on 2026-12-01, as #3111 asked, so every earlier version of each screen is in LFS too.
**First recorded:** 2026-12-01, in #3112.

The images in `docs/spec/screens/`, the desktop app's and the phone's, are committed as Git LFS's pointers, and GitHub's LFS storage holds the images. A clone or a checkout downloads only the images of the commit it checks out. The galleries compare against them and accept them as before, and git-lfs turns an accepted image into a pointer when it's committed. `tools/policy` checks that every image staged there is a pointer, since on a machine without git-lfs `git add` commits the image itself and says nothing. In CI only the guide reads them, in CI's `guide` job and the site's, so only those fetch them.

The screens were the history's weight. On 2026-12-01 a full clone downloaded 755 MB, 719 MB of it earlier versions of the screens, and they added 150 to 270 MB a week, since a change to how the app looks rewrites dozens of them. A checkout of the whole history, as the release and TestFlight workflows need for the version, spent 20 to 45 seconds downloading them.

## Chosen over

- **Keeping them in git, with partial clones wherever the history is needed.** Checkouts stay fast, but the repository grows by about a gigabyte a month, and anyone's first full clone downloads all of it.
- **A repository of their own, as a submodule.** A change to a screen would be two PRs, and this one's would show only the submodule's commit moving, not the pictures.
- **A hash of each screen's pixels in the repo, and the images elsewhere.** The gallery compares exactly, so a hash is enough to test against, but the spec, the guide and every PR show the pictures, so every machine that accepts a screen would need credentials to upload one, and the spec's pages wouldn't show them on GitHub.
- **Smaller PNGs.** Compressing them harder slows the growth without stopping it, and can be done as well.

## What it costs

- **Every machine that runs a gallery or commits a screen needs git-lfs.** Without it, the checkout has pointers in the images' place, which the gallery says how to fetch, and `cargo test -p policy` refuses a screen committed as the image itself.
- **LFS keeps every version, and is billed for it.** The organization's plan includes 250 GiB stored and 250 GiB downloaded a month, and more cost $0.07 a GiB a month to store and $0.0875 a GiB to download, as of 2026-12-01.
- **CI's `guide` job downloads the current screens, about 90 MB, each time it runs.**
- **Rewriting the history changes every commit's ID,** so branches based on the old history are rebased onto the new one, and links to an old commit go to the copy GitHub keeps for its pull request.
