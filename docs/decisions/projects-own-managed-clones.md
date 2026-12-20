# Each project owns its managed clones

**Decided on 2026-12-16.**

On a shared machine, Roundhouse makes a separate managed clone for each project that uses a repository. Workspaces in the same project share it. Archiving the project keeps its clones so workspaces can return to their branches. Deleting the project permanently removes its clones.

Sharing a clone by repository address saves disk space and a download. It also shares local branches, stashes and the worktree list across projects. Checking out a branch in one project can prevent someone checking it out in the other. Deleting the clone would have to account for another project starting to use it during cleanup.

Separate clones let projects work independently. We accept the extra storage and download. If someone chooses the same folder for two projects, both use the git repository they chose.

An existing worktree points to its original clone, which can hold the only copy of an unpushed commit. Older workspaces keep using that clone, including on restore. New workspaces use the project's separate clone.
