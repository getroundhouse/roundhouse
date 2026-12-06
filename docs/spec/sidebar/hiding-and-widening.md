# Hiding and widening

The window has two sidebars: the sidebar on the left, with the workspaces, and the sidebar of changes on the right. Either can be hidden, to give the chat more room, or dragged wider or narrower.

- **The button at the window's top left hides the sidebar, and shows it again.** It stays in the same place whether the sidebar shows or not. What's before it in the top left corner differs by platform, as `window.md` says. Its tooltip says Hide sidebar or Show sidebar, with its key, `Cmd-B`, which hides and shows the sidebar too. The button at the other end of the workspace's header does the same for the sidebar of changes, as `Cmd-Shift-B` does.

  | Platform | Where `Cmd-B` works |
  |---|---|
  | Mac | Wherever the keyboard is |
  | Linux | Everywhere but in a terminal, which leaves it to the program running in it. There the button and the View menu still hide the sidebar |
  | Windows | Everywhere but in a terminal, which leaves it to the program running in it. There the button and the View menu still hide the sidebar |

  **The sidebar hidden, with the workspace's header starting after the button that shows it again.**

  ![The sidebar hidden](../screens/sidebar-hidden.png)

- **While the sidebar is hidden, the main pane widens into its room,** in every workspace, until the sidebar is shown again. What's in the strip along the window's top starts after the buttons in the top left corner, whether that's the workspace's header or Home's bar. An error takes the strip along the top, starting after those buttons, and the header moves down under it, starting at the window's left edge.
- **Both sidebars slide open and shut, each moving out past its edge of the window,** so it's plain where it went. What's beside a sidebar moves with it, so nothing jumps. A sidebar turned back partway slides back from where it had got to. When the system asks for reduced motion, a sidebar opens and shuts at once.

  | Platform | What asks for reduced motion |
  |---|---|
  | Mac | Reduce motion, in Accessibility's Display settings |
  | Linux | The desktop's setting for reduced motion, which GNOME and KDE set from their switches for animation |
  | Windows | Animation effects turned off, in Accessibility's Visual effects settings |

- **Dragging a sidebar's inner edge makes it wider or narrower,** between a narrowest and a widest width, always leaving room for a chat between the two sidebars. The pointer, and a short bar on the edge, show it can be dragged. Widening the sidebar on the left can push the sidebar of changes as narrow as it goes. The sidebar of changes widens only into the room the other leaves. Each width holds in every workspace, and comes back when a hidden sidebar is shown again. The widths, and whether each sidebar is hidden, last until the app quits.

  **The pointer on the sidebar's inner edge, which shows it can be dragged.**

  ![The sidebar's edge under the pointer](../screens/sidebar-edge.png)

- **A sidebar dragged close to its usual width takes it exactly,** so the usual layout is easy to get back to. Its usual width is the one it has until it's first dragged. Where that width doesn't fit in the window, it isn't taken. As the edge arrives, the trackpad gives one tap you can feel, so the place can be found without looking.

  | Platform | The tap |
  |---|---|
  | Mac | A Force Touch trackpad taps, when macOS's settings for it allow |
  | Linux | Nothing taps yet, and #548 is for tapping the touchpad |
  | Windows | Nothing taps yet, and #547 is for tapping the touchpad |

- **In a window too narrow for both sidebars at their widths, the sidebar of changes gives way first, and then the sidebar on the left.** Each gives way to leave room for a chat between them, and no further than its narrowest. In a window narrower still, the room between them shrinks instead. Each is as wide as it was dragged again once the window has room. Where no changes show, such as on Home, the sidebar on the left gives way only to leave room beside it. A sidebar sliding away gives up its room as it goes, and the other widens into it.
