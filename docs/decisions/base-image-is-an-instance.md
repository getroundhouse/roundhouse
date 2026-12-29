# A base image is an instance, built through a worker

**Status:** Decided, built in part: the hub builds one with no script, and another once it's old.
**First recorded:** 2026-11-11, when the provider protocol was settled. Written down in #2002.

A base image is an ordinary instance that has been set up and then turned into something other instances are copied from. The hub creates one plain instance and has its worker prepare a worktree for every repository in the project. If any repository fails, the hub discards the instance. The project's image script runs with a log, the way a setup script runs. The hub keeps that script for the project on that provider, and sends it. The hub then asks the provider to make the instance a base image, with `make_base_image`. The provider ends what runs there, copies the disk and removes the machine, so the hub never stops one. For Incus that's a snapshot, and for EC2 it's `CreateImage`. A base image can't start again.

No workspace on such a provider starts before its project has a base image. Roundhouse needs things on a machine whether or not a project has a script, so a project with none still gets one, which holds all its clones.

**The hub records what it built.** For each base image it records the project, provider, build time and commit of each repository. The newest completed build is the one the hub asks to copy. A missing disk doesn't erase the record of that build.

**The provider knows which images still exist.** Its list of instances marks the base images. The hub keeps that inventory as an [observation](../principles/what-the-hub-keeps.md) in memory, since the same name can refer to a different provider after a restart. A failed read leaves the last reading at its original time.

When a copy reports a missing image during workspace creation or restore, the hub checks the provider's list again. Only a successful read can confirm the loss. If the selected image is gone, the project has **no active image** on that provider. An older image can still be there, but switching to it takes an explicit choice.

Workspaces waiting for a replacement share one build. If it fails, the project still has no active image. The next request tries again.

After a build the hub counts only images the provider still lists for that project. It keeps the newest two so there's one to go back to. If it can't read the list, it leaves the images alone.

The hub builds a project's first image as its first workspace on a provider is made. It builds another when a workspace starts from an image a week old. After a day, it also builds another if the chosen repository's default branch has moved on from its recorded commit. Adding a repository leaves the current image in use until the next build. Not built: the hub keeps no script to send and no hash of one, and builds no image when asked.

## Chosen over

- **A separate provider protocol for building images.** The provider would have to run the script, keep its log and hold the credentials it needs. The worker protocol already carries all three for setup scripts.

## What it costs

A provider has to let the hub destroy a base image while workspaces copied from it still run, or the number kept isn't bounded. Incus keeps what its ZFS clones depend on until they're gone, and an EC2 instance doesn't need its AMI.
