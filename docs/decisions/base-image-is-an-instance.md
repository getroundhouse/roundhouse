# A base image is an instance, built through a worker

**Status:** Decided, built in part: a worker sets a machine up when asked, and no hub asks.
**First recorded:** 2026-11-11, when the provider protocol was settled. Written down in #2002.

A base image is an ordinary instance that has been set up and then turned into something other instances are copied from. The hub creates a plain instance and has its worker clone the project's repository and run the project's image script, with a log, the way a setup script runs. The hub keeps that script for the project on that provider, and sends it. The hub then asks the provider's adapter to make the instance a base image, with `make_base_image`. The adapter ends what runs there, copies the disk and removes the machine, so the hub never stops one. For Incus that's a snapshot, and for EC2 it's `CreateImage`. A base image can't start again.

No workspace on such a provider starts before its project has a base image. Roundhouse needs things on a machine whether or not a project has a script, so a project with none still gets one, which holds its clone.

The hub keeps a record of each base image: its project, its provider, the commit, and a hash of the script. The newest one that finished building is the current one, and a new workspace is a copy of it. For each project and provider the hub keeps the current one and the one before it, so there's one to go back to, and destroys older ones.

`make_base_image` is in the provider protocol, and `PrepareBaseImage` in the worker's, which clones and runs the script. The rest isn't built: the hub sends neither, and keeps no record of a base image.

## Chosen over

- **Base images as another kind of thing in the provider protocol,** which an adapter builds from a script, lists and deletes. The adapter would have to run the script, keep its log and hold the credentials it needs. Built through a worker, all three go through the worker protocol, which already carries them for setup scripts, and an adapter only makes, copies and removes VMs. The protocol also keeps no list of images, since the hub's records say which exist.

## What it costs

A provider has to let the hub destroy a base image while workspaces copied from it still run, or the number kept isn't bounded. Incus keeps what its ZFS clones depend on until they're gone, and an EC2 instance doesn't need its AMI.
