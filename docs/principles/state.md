# Who owns each piece of state

**Decide who owns the state before choosing where to change the code.** Each fact has one owner. Every other copy is a cache.

## Owners

- **A client keeps or computes only state specific to its device**, such as the open workspace, selected chat and scroll position. It may cache shared state from the hub.
- **The hub records what clients must agree on**, including after a restart. If a client independently stores, fetches or computes shared state, move that work to the hub. Change the protocol if needed, even when a client-only fix would be smaller.
- **Outside systems retain ownership.** The hub can cache a pull request's status, but GitHub decides it. See [what a hub serves](serving.md).

A second client can display the same GitHub code and resume sign-in, so the hub records it. Only the client that started a tool server sign-in can receive the callback. The sign-in URL contains a secret, so the hub keeps it in memory for that client alone.

**Key state by what it describes.** Push access belongs to a repository, which may be one of several in a project. Workspaces on the same branch share its pull request.

**Keep personal state on the hub, keyed by person.** Scroll position belongs to the device. The hub tracks how far each person has read in a chat and keeps their unsent prompts. *Not built:* the single-user hub stores both on session and workspace records. *Unconfirmed.*

Unsaved file edits stay in app memory because leaving the file saves them to the worktree.

**Read facts from the record or event that states them.** Use the session record for pending approvals. An apparently unanswered request may have an answer on another page of the log.

## What an app keeps on its device

Give each kind a type that hides storage from callers. Share the type across apps and supply the storage location. Use a trait only where platform storage differs, currently just for secrets.

| Kind | Storage requirements |
|---|---|
| Settings (choices made in Settings) | Show changes immediately and report save failures |
| Preferences (what the app remembers from use) | Save quietly. Forgetting which workspace was open costs little |
| Paired hubs | Persist reliably. Forgetting a hub removes its secret |
| Secrets | Encrypt the device key and pairing tokens for this device alone. The CLI keeps its key in a user-only file outside any hub's data directory |
| Recordings | With consent, keep dictation, its context and the text sent. Write as the person speaks, restrict access to that user and never transmit it |
| Downloads | Exclude from backups because they can be fetched again |

*Unconfirmed:* the storage requirements, shared types and use of a trait. *Not built:* the secrets trait and a shared type for paired hubs. The desktop app keeps paired hubs and some preferences in settings. The iPhone app stores its hub separately.

## What's stored

Preserve data written by a newer build if this build can't read it. Treating it as absent risks deleting it on downgrade. *Unconfirmed.*

## The database

The hub migrates its database forward only. The separate [observation cache](keeping-observations.md) is disposable.

- Refuse a database from a newer build or one older than the **floor**, the oldest release this build can update from. Leave it untouched. The floor moves only at a worker protocol break. *Unconfirmed:* only the hub log tells the user which release to run first.
- Back up the database before migrating because the previous build can't open it afterwards. Abort startup if the copy fails. Keep attachments as files in the hub's data directory so database backups skip them.
- Run migrations in order, each in a separate transaction.
- Rewrite old data once in a migration. Convert older workers' messages as they arrive at the hub. Only these two places read the old form. Neither writes it. *Unconfirmed.*
