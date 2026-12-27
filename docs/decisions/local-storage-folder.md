# Local keeps managed clones, worktrees and temporary files under one folder

**Status:** Decided on 2026-12-20. Its `tmp/` folder is replaced by [temporary-files-stay-with-the-machine.md](temporary-files-stay-with-the-machine.md).

Under **Machine providers → Local**, one setting chooses a folder on the hub computer. It defaults to `~/roundhouse`, keeping the default worktree paths. The setting covers three subfolders.

- `clones/` holds each [project’s managed clones](projects-own-managed-clones.md). They keep local branches when a workspace is archived.
- `workspaces/` holds the worktrees, including build output and dependencies that tools write there.
- `tmp/` gives each workspace a private temporary folder outside its worktree. A process that outlives the workspace can’t recreate the worktree by writing a temporary file.

One choice of drive covers both frequent writes during builds and the space that Git history and large files take. Moving only worktrees would leave temporary writes on the system drive. Keeping clones with the hub would let someone use a disposable build disk, but large repositories would still fill the hub’s drive.

The chosen drive can hold the only copy of unpushed commits. Clones and temporary files stay private. If the drive is missing, the hub stays available and says which drive to reconnect. Local never silently switches to another drive.

Changing the setting leaves existing clones and worktrees in place. They keep their paths, including on restore, until a deliberate move preserves Git’s links between them and the branches in each clone.

The hub’s data directory stays independent. The setting doesn’t move a checkout someone supplied, another provider’s files or a tool’s cache outside these folders.
