# Temporary files stay where the machine keeps them

**Status:** Decided on 2026-12-26.

Roundhouse leaves `TMPDIR`, and `TEMP` and `TMP` on Windows, as it finds them. Agents, terminals and scripts use the same temporary folder as the person's other programs. This replaces the `tmp/` folder in [local-storage-folder.md](local-storage-folder.md). The rest of that record stands.

Programs expect the folder to last as long as the login and to be the same for every program the person runs. They keep more in it than scratch files:

- **A shared server's working files.** One sccache server serves every build on a machine, and writes to the `TMPDIR` of whichever build started it.
- **A record of a daemon that's running.** Without `XDG_RUNTIME_DIR`, the 1Password CLI looks in `TMPDIR` for its daemon, and starts another if it finds none.
- **Locks.** SwiftPM locks its cache in the home folder with a file in `TMPDIR`.

A process's environment passes to everything it starts, so no setting reaches only the files an agent makes.

What this was chosen over:

- **A folder for each workspace, removed on archive.** It cleaned up at once and could be browsed in All files. But archiving the workspace that started sccache broke uncached builds in every other one, each workspace started its own 1Password daemon, and locks held in one weren't seen in another.
- **One folder for every workspace, in Local's storage folder.** It kept temporary files on the chosen drive. Roundhouse would have to clean it, and its workspaces still wouldn't share locks and daemons with the person's other programs.
- **An empty folder left behind on archive.** It kept sccache working, and did nothing for locks and daemons.

Temporary files aren't removed on archive and don't follow Local's storage folder. Someone who wants them on another drive sets `TMPDIR` in their shell profile, for every program their shell starts. Agents are told to put the files they make in `.context/`, which goes with the worktree. They use a temporary folder only for work the worktree would get in the way of, such as a throwaway project that would pick up the repository's settings.
