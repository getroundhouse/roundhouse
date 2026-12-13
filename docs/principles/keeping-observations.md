# Keeping observations

## Where it comes from

- **Worker reports replace the previous reading in full.** Accept them only from the workspace's current worker. *Unconfirmed.*
- **Merge partial agent reports by part and timestamp.** A replay must never overwrite a newer reading. Repeating a value doesn't notify clients. Account usage limits, for instance, can arrive one window at a time. *Unconfirmed.*
- **Accept a session's reports only from its current run.** Reports outside the log are `AsOf` even while the agent runs. *Unconfirmed.*
- Clear facts valid only for one run, such as its tool servers, when the run ends or a new one starts. They stay unknown until reported again.

## Where the hub keeps it

**The cache is disposable and separate from the hub database.** A file version mismatch empties the cache. A change to one kind's format invalidates only that kind. Neither needs a backup or migration.

Keep observations in memory and in the cache file. On restart, restore each as of its last read. Keep values that expire with the hub only in memory. A discarded value the hub can't request stays unknown until its owner reports it again, possibly forever.

*Not built:* coverage is partial. The types implementing `Kind` in `crates/hub/src/hub/observations/` define what is cached. `IN_MEMORY_ALONE` marks exceptions, including the worker build and offered release.

**Forget observations with their subject.** Check the database before accepting a late report. Archiving a workspace removes worktree observations such as change counts, files and branches until restore. Keep GitHub observations for the archived workspace because Home still shows its pull request.

Cache GitHub data once per subject. Derive separate observations for each use, such as a chip and the workspace's pull request summary. Forget them when their source expires. See [outside systems](outside-systems.md).

Keep observations no view displays off the client feed. GitHub profile names and email addresses used for commit authorship go only to workers. *Unconfirmed.*

## Keeping a copy

`client-core` keeps the newest revision, just as for a [record](records.md), regardless of subscription level. Clients read each fact in the single form their hub sends it.
