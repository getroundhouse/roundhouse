# A machine whose hub is a service keeps a copy of the build in a system folder, with `roundhouse` on the PATH

**Status:** Decided.
**First recorded:** 2026-12-02, in #3178.

`roundhouse hub install` copies the build it's run from into a system folder, `/usr/local/lib/roundhouse`, which only an administrator can change, and makes `/usr/local/bin/roundhouse` a link to its `roundhouse`. Every user of the machine can then type `roundhouse`, and `sudo -u agent -H roundhouse device pair` finds it, whoever the hub runs as. *Unconfirmed:* the two paths.

The hub is as [its archive's record](hub-package.md) says. Its builds stay in its user's data directory, where it updates itself with no administrator. So the copy stays the build that was installed, and falls behind its hub. A command the hub's user types is run by the build their hub is on: the copy starts that build's `roundhouse` in its own place. Anyone else who types one is told who the hub runs as.

## Chosen over

- **Everything in the hub user's own folders, with a link in that user's `bin`,** as the GitHub Actions runner and rustup keep theirs. The link is on that user's PATH alone, so an administrator on a machine whose hub runs as another user would type the long path into its data directory. `hub install` and `hub uninstall` run as root, and the only build to run would be one that anything an agent runs can replace, so an agent on a limited account could become root.
- **A link on the PATH to the build the service is on,** which would never fall behind. Root would run what the hub's user can replace, as above.
- **The hub's builds in the system folder too,** as GitLab Runner and Ollama keep theirs. Updating would need an administrator, where a button in the app updates a hub now.
- **A package, such as Homebrew's or apt's,** which the archive's record chose against.

## What it costs

- **A second copy of the build on disk,** which no update replaces.
- **The installer does more as root:** it copies the build and makes the link.
- **The command hands over to another build,** or it would speak an older protocol than its hub, and two breaks behind could only stop it.
- **Root never runs the hub's own build.** `sudo roundhouse hub install`, typed long after installing, runs the copy, which can be older than the hub. So installing never moves a service back to an older build.
