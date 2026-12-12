# A base image is an instance, built through a worker

**Status:** Decided, built in part: the hub builds one with no script, and another once it's old.
**First recorded:** 2026-11-11, when the provider protocol was settled. Written down in #2002.

A base image is an ordinary instance that has been set up and then turned into something other instances are copied from. The hub creates a plain instance and has its worker clone the project's repository and run the project's image script, with a log, the way a setup script runs. The hub keeps that script for the project on that provider, and sends it. The hub then asks the provider's adapter to make the instance a base image, with `make_base_image`. The adapter ends what runs there, copies the disk and removes the machine, so the hub never stops one. For Incus that's a snapshot, and for EC2 it's `CreateImage`. A base image can't start again.

No workspace on such a provider starts before its project has a base image. Roundhouse needs things on a machine whether or not a project has a script, so a project with none still gets one, which holds its clone.

The hub keeps a record of each base image: its project, its provider, the commit, and a hash of the script. The newest one that finished building is the current one, and a new workspace is a copy of it. For each project and provider the hub keeps the current one and the one before it, so there's one to go back to, and destroys older ones.

The hub builds a project's first image as its first workspace on a provider is made. It builds another once a workspace is made from one a week old, or from one a day old that the default branch has moved on from. Not built: the hub keeps no script to send and no hash of one, and builds no image when asked.

## Chosen over

- **Base images as another kind of thing in the provider protocol,** which an adapter builds from a script, lists and deletes. The adapter would have to run the script, keep its log and hold the credentials it needs. Built through a worker, all three go through the worker protocol, which already carries them for setup scripts, and an adapter only makes, copies and removes VMs. The protocol also keeps no list of images, since the hub's records say which exist.

## What it costs

A provider has to let the hub destroy a base image while workspaces copied from it still run, or the number kept isn't bounded. Incus keeps what its ZFS clones depend on until they're gone, and an EC2 instance doesn't need its AMI.
