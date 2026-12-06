# Rows

What a workspace's row in the sidebar says of the workspace: its mark, how many lines it has changed, and the pencil, clock and button at the row's right end. When a row's name is bright is in `sidebar/unread.md`.

- **A workspace's mark, the half circle of fine dots before its name, has three parts: a fan, a light and a turntable.** The fan is in the colour of where the workspace's pull request stands, whether or not the workspace has been opened. It's there as soon as the app opens, since the hub keeps each workspace's pull request. The light and the turntable speak for the workspace's chats, as the next rule says. `components.md` has how each part is drawn.
- **A workspace's light and turntable speak for its open chat with the most going on.** Its open chats are those with a tab. The light is lit while an agent works, or has left something running, such as a command in the background. The turntable is red while a chat has stopped short, which is when its agent went away mid-turn or its newest turn failed. A chat whose agent is working comes first, then one that stopped short, then one that only left something running. A chat whose turn failed has stopped short, whatever it left running, since it needs you more. A reply you haven't read, or a chat waiting on you, changes nothing in the mark, since the workspace's name says so, as `sidebar/unread.md` says.
- **A workspace's row shows how many lines it has added and removed,** leaving out either number when it's none. Nothing shows until the hub has read them, or for a workspace with no changes. Nothing shows either while the row says what the workspace is waiting for instead, such as `Archiving…`.
- **A workspace's lines change within a moment of a file changing in it,** while the workspace is showing in the app on any device. It doesn't matter who changes the file, so an edit made in an editor shows as the agent's edits do. A build writing into a folder that git ignores changes nothing. While no device shows the workspace, its lines are as last read, and drawn fainter. They're read again as a turn ends, and as the workspace's branch changes, such as with a commit or a switch to another branch. After the hub starts again, they stay as last read until something starts the workspace's agents again, such as a prompt.
- **A workspace's row shows a pencil while something typed or attached in it isn't sent,** in a chat's composer or as an answer to an agent's question. So a prompt left half-written in another workspace isn't forgotten. The workspace showing has no pencil, since what's typed in it is in view, but it has one while Home shows in the main pane. What's typed and attached in a composer is kept, so the pencil is there when the app opens again, and in the app on every device. *Not built:* an answer being typed shows a pencil only in the app it's typed in, and only once that app has opened its chat (#2015).

  **Something typed in two workspaces that aren't showing, with the pointer on one of them.**

  ![Something typed in two workspaces](../screens/drafts.png)

- **The end of a workspace's row is always in one order:** its lines, the pencil, a clock, then the button that archives it. The clock shows when the cache of one of the workspace's chats is about to expire, as `chats.md` says under The prompt cache. The button appears when the pointer comes onto the row, and what's before it slides left to make room. The clock doesn't show while the row says what the workspace is waiting for instead, such as `Archiving…`.

  **The pointer on a row with something typed in it and a chat whose cache is about to expire: the pencil, the clock, then the button that archives it.**

  ![A row's pencil, clock and archive button](../screens/row-end.png)
