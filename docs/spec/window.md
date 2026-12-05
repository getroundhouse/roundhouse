# The window

The window holds all of the app. The app draws no title bar above it, so what a title bar usually does happens elsewhere. This file says what stands in for a title bar on each platform, and where the window's buttons are.

| File | Covers |
|---|---|
| `window/opening.md` | Where the window opens, and which workspace it opens on |
| `window/windows-buttons.md` | The three window buttons the app draws on Windows, at the right end of the strip |

- **The app draws no title bar, so the sidebar and the workspace's header run up to the window's top edge.** The strip along the window's top is as tall as the header, and stands in for a title bar. When the app reports an error, such as that it couldn't fetch something, the error shows in a band across the top of the window beside the sidebar, and the header sits below it.
- **The window's buttons, which close it and change its size, are where the platform puts a window's buttons.** The window's top left corner, over the top of the sidebar, ends with the button that hides the sidebar, as `sidebar.md` says. What comes before that button differs by platform too.

  | Platform | The window's buttons | Before the button that hides the sidebar |
  |---|---|---|
  | Mac | The system's, which close, minimize and zoom the window, in its top left corner. They're as far from the window's top as from its side. | The window's buttons |
  | Linux | The app draws none, and whether the system draws its title bar above the window depends on the desktop (#794). | The button that opens the menus, as `menus.md` says |
  | Windows | Windows' three, which the app draws at the right end of the strip, as `window/windows-buttons.md` says. | The button that opens the menus, as `menus.md` says |

- **Dragging the strip moves the window, as dragging a title bar does.** What a double click on the strip does depends on the platform.

  | Platform | A double click on the strip |
  |---|---|
  | Mac | Does what the Mac's setting for it says, such as zooming the window. |
  | Linux | Does nothing. |
  | Windows | Maximizes the window, or, if it's already maximized, restores it to its earlier size. |

- **A press on something in the strip goes to that thing, and doesn't move the window.** Some things sit in the strip, such as the header's buttons, the search along Home's top, and each sidebar's edge, which is dragged to widen the sidebar. Pressing the strip itself doesn't move the keyboard focus. So if you were typing in the composer, what you type next still goes there.
