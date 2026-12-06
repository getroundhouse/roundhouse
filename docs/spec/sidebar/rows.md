# Rows

What a workspace's row in the sidebar says of the workspace: its mark, how many lines it has changed, and what's waiting at the row's end. A row's name, and when it's bright, are in `sidebar/unread.md`.

- **A workspace's mark shows where its pull request stands,** whether or not the workspace has been opened. The hub keeps each workspace's pull request and sends it to every client, as `workspaces.md` says.
- **A workspace's mark speaks for its open chat with the most going on.** A chat whose agent is working comes first, then one that stopped short, then one that only left something running, such as a command in the background. A chat whose turn failed is stopped short, whatever it left running, since it needs you more.
- **A workspace's row shows how many lines it has added and removed,** leaving out either one when it's none. Nothing shows while the hub doesn't know them, or for a workspace with no changes. Nothing shows either while the row says what the workspace is waiting on the hub for, such as `Archiving…`.
- **A workspace's lines change within a moment of a file changing in it,** while any client shows the workspace. It doesn't matter who changes the file, so an edit made in an editor shows as the agent's edits do. A build writing into a folder that git ignores changes nothing. While no client shows the workspace, its lines are as the hub last read them. The hub reads them as a turn ends, and as the workspace's branch moves, such as with a commit.
- **A workspace's row shows a pencil while something typed or attached in it isn't sent,** in a chat's composer or as an answer to a question. So a prompt left half-written in another workspace isn't forgotten. The workspace showing has no pencil, since what's typed in it is in view, but it has one while Home shows in its place. The hub keeps what's typed and attached in a composer. So a row has a pencil for it from before the app opened, and in every client. *Not built:* a row has a pencil for an answer being typed only once this app has shown the workspace (#2015).

  **Something typed in two workspaces that aren't showing, with the pointer on one of them.**

  ![Something typed in two workspaces](../screens/drafts.png)

- **The end of a workspace's row is always in one order:** its lines, the pencil, the clock, then the button that archives it. The clock shows when the cache of one of the workspace's chats is about to expire, as `chats.md` says under The prompt cache. While the pointer is on the row, the button comes, and what's before it slides aside to make room. The clock doesn't show while the row says what the workspace is waiting on the hub for, since that's the workspace going or coming back.

  **The pointer on a row with something typed in it and a chat whose cache is about to expire: the pencil, the clock, then the button that archives it.**

  ![A row's pencil, clock and archive button](../screens/row-end.png)
