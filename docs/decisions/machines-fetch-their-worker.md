# A machine fetches its own worker from its hub's published archive, and hub archives stay published

**Status:** Decided, and built, for microsandbox, the one provider there is that makes machines. The worker now ships in [its own archive](separate-worker.md).
**First recorded:** 2026-12-02, in #3208.

A worker on a machine a provider makes is its hub's own build. Each release already publishes its hub as [an archive](hub-package.md) for each OS and processor, and that archive's daemon is the worker for that kind of machine. So a hub holds no worker for another kind of machine. When it starts a machine, it says where the archive of the hub's version is published for that machine, and what it must hash to. The provider has the machine fetch it, check it, and only then run it. A sandbox fetches it as its setup fetches its packages. An EC2 instance, which nothing can write a file into, fetches it by a command.

For that, a hub's archive stays published once the feed stops listing its release, where a release's packages are deleted then. The feed lists only the newest few releases, and a hub can run one for much longer. So beside each archive is a record, signed with the feed's key, which names the release and the archive, with its size and checksums. A hub checks the record's signature, and that it names the hub's own version, before it passes on what the record says.

How long archives are kept isn't decided. Every one is kept until releases have channels, when most of what's published now would be nightly releases that can expire quickly.

## Chosen over

- **The workers in every hub's download,** which is what [the archive's record](hub-package.md) first chose, for Linux workers. Every download would carry each other kind of machine's worker, at about 22 MB each. Each platform's release would wait on every other platform's build of the same commit, so one that failed would hold back all of them.
- **The hub downloading each worker as it lands on a version, and keeping it.** No archive would have to stay published, and what a hub tells a provider wouldn't change. But the hub would gain a download, a cache and its cleanup. And a provider that can't write a file into its machines, such as EC2's, would need somewhere to stage the hub's copy.
- **The feed listing every release whose archive is kept,** in place of a record beside each. Nothing more would be signed. But the feed, which every app and hub downloads each time it looks for an update, would grow by about 200 bytes a release.
- **The hub storing what the feeds say of its version as it updates.** Nothing more would be published. But the hub would gain state, and a provider added later, or a platform that published a release late, would find it gone from the feed.

## What it costs

- **Storage that only grows,** until there's a rule for it: about 105 MB for each release, across a Mac and Linux on both processors.
- **A machine has to reach where releases are published,** as it already has to reach a relay and its packages.
- **Every new machine downloads its worker,** until a base image holds one.
- **A release one platform never published has no worker for that platform's machines,** so a hub on it can't start one until it updates. A hub installed as a service isn't offered such a release, as `docs/spec/updates.md` says.
- **Each release signs a second file.**
