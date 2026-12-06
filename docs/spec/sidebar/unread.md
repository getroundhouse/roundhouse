# Replies you haven't read

Seeing which chats have a reply you haven't read, or are waiting on you, without opening each one, and marking a chat or a workspace read or unread.

- **A chat that needs a look has its name at full brightness, in its tab and in its workspace's row.** A chat needs a look when it has a reply you haven't read, or when it's waiting on you for an answer or an approval. Every other name is muted, so the agents that have finished or are stuck since you last looked stand out. That includes the selected workspace's name and the open chat's title, which look as they do when they aren't selected.

  **Replies you haven't read, in another workspace and in this one's other chat, which the sidebar shows by each workspace and the tabs by each chat.**

  ![Replies you haven't read, in the sidebar](../screens/unread.png)

  ![The other chat's tab, with a reply you haven't read](../screens/unread-tab.png)

- **A chat waiting on you stays bright until it's answered, even while it's showing.** Its mark doesn't change for it, since what's about you is on the name, as `components.md` says of the mark.
- **A reply is what the agent said as its turn ended.** A turn the agent was cut off from leaves no reply to read, and its chat shows as stopped short instead.
- **A reply is read once its chat is showing in the window in front,** whether the reply comes while the chat is showing or the chat is shown later. A reply that comes while another app is in front waits until you come back to the app. The hub keeps how far each chat is read, so every device you use agrees on what's read.
- **Right-clicking a chat's tab or a workspace's row marks it read, or unread again.** Marking a workspace read reads all its chats. Marking it unread marks the newest reply in the chat last worked in. A chat marked unread stays unread while it's showing, until you go to another chat, workspace or app and come back to it.
- **`Cmd-Shift-U` marks the workspace showing read, or unread again,** as its row's menu would. It's the key Mail uses to mark a message. Mark as Unread in the File menu shows the key, as `menus.md` says.
- **The app's icon in the Dock has a badge with how many workspaces have a chat that needs you,** so what the sidebar shows can be seen from another app. There's no badge while no workspace has one. A chat needs you while its name is bright here, or while it's stopped short, as `settings.md` says under Notifications. Two chats in one workspace count once, as one row shows them. *Not built:* a badge on Windows and Linux (#2436).
- **The badge counts what the sidebar shows, rather than what you were told of,** so a chat that needed you as the app opened counts. So does the chat you're looking at while it waits on you, since showing a chat reads its reply but answers nothing. The badge counts only the hub the window shows. It shows with notifications turned off, since it says how things stand rather than interrupting. A Mac shows it once the app's notifications are allowed with badges, as `settings.md` says under Notifications.
