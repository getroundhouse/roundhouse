# Replies you haven't read

Seeing which chats have a reply you haven't read, or are waiting on you, without opening each one, and marking a chat or a workspace read or unread.

- **A chat that needs a look has its title at full brightness in its tab, and its workspace's name is at full brightness in the sidebar.** A chat needs a look when it has a reply you haven't read, or when it's waiting on you to answer a question or approve something. Every other name is muted, so the agents that have finished or are stuck since you last looked stand out. Being selected doesn't brighten a name: the selected workspace and the chat showing are muted too, unless they need a look.

  **Replies you haven't read, in another workspace and in this one's other chat, which the sidebar shows by each workspace and the tabs by each chat.**

  ![Replies you haven't read, in the sidebar](../screens/unread.png)

  ![The other chat's tab, with a reply you haven't read](../screens/unread-tab.png)

- **A chat waiting on you stays bright until you answer, even while it's showing.** Showing a chat reads its reply, but answers nothing.
- **A reply is what the agent said as its turn ended,** whether the turn finished or failed. A turn that ended because its agent went away, such as its process stopping, leaves no reply to read, and its chat shows as stopped short instead.
- **A reply is read once its chat is showing in the window in front,** whether the reply comes while the chat is showing or the chat is shown later. A reply that comes while another app is in front waits until you come back to the app. The hub keeps how far each chat is read, so the app on every device agrees on what's read.
- **Right-clicking a chat's tab or a workspace's row opens a menu that marks it read, or unread again.** It offers Mark as read while there's a reply you haven't read, and Mark as unread once everything is read. Marking a workspace read reads all its chats. Marking it unread marks one reply unread again: the newest, in whichever of its open chats with a reply someone last sent something to. A chat marked unread stays unread while it's showing, until you go to another chat, workspace or app and come back to it.
- **`Cmd-Shift-U` marks the workspace showing read, or unread again,** as its row's menu would. Its item in the app's menus shows the key, as `menus.md` says.
- **The app's icon has a badge with how many workspaces have a chat that needs you,** so what the sidebar shows can be seen from another app. There's no badge while no workspace has one. A chat needs you while it needs a look, or while it's stopped short, as `settings.md` says under Notifications. Two chats in one workspace count once, as one row shows them.

  | Platform | The badge |
  |---|---|
  | Mac | On the app's icon in the Dock, once the app's notifications are allowed with badges, as `settings.md` says under Notifications. |
  | Linux | *Not built:* no badge yet (#2436). |
  | Windows | *Not built:* no badge yet on the taskbar (#2436). |

- **The badge counts what the sidebar shows, rather than what notifications told you of,** so a chat that needed you as the app opened counts. So does the chat you're looking at while it waits on you. The badge counts only the selected hub's workspaces, as `sidebar.md` says of choosing a hub. It shows with notifications turned off, since it says how things stand rather than interrupting.
