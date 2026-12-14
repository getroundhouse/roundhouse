# One image script runs from the folder containing all the project's worktrees

**Status:** Implemented.
**First recorded:** 2026-12-12.

A project with just `api` builds it with `(cd api && cargo build)`. When someone adds `web`, the command still works. The script can build both in order.

```sh
set -e
(cd api && cargo build)
(cd web && pnpm install && pnpm build)
```

The hub keeps one optional image script for the project on each named provider. Once every worktree is ready, the worker runs the script once from the folder containing them all, even for one repository. Only then can the provider [keep the machine as a base image](base-image-is-an-instance.md).

An agent writing the script needs to know where it starts and the exact folder name of each repository in the image.

## Chosen over

- **A script per repository.** The project would need another way to install shared tools once and choose which repository to build first.
- **Starting inside the only repository.** A bare `cargo build` would work until someone added a second repository and the starting folder changed.

## What it costs

A script that builds a repository has to name its folder, even when there's only one. Adding another repository with the same name can [change both folder names](../guide/concepts/projects.md#multi-repo-projects), so the script may need an edit.
