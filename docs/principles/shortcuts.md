# Keyboard shortcuts

**A shortcut acts on the visible target and respects the control that has focus.** When a terminal covers a chat, [Stop Agent can't stop the hidden chat](../../apps/desktop/src/app/shortcuts.rs). On Windows and Linux, the terminal's program gets Ctrl-W. Ctrl-Shift-W closes the tab.

## Where people learn shortcuts

- **Tooltips describe a click.** Show the shortcut in plain text only if pressing it does exactly what clicking does now. When Send becomes Stop, the hint changes too.
- **Menus teach the shortcuts for their choices.** Put each shortcut in plain text at the end of the row it activates. Right-click menus omit keys because opening one is already a shortcut.
- **The [command palette](../../apps/desktop/src/app/palette/commands.rs) lets people find and run available actions by name.** Keycaps beside a result teach the shortcut for next time. The footer shows which keys work inside the palette.
- **The [shortcut reference](../../apps/desktop/src/app/palette/reference.rs) lets people look up every shortcut without running it.** Support search by action or key. Group results by where they work, even when another control has focus.

## Adding or changing a shortcut

**Define each binding once.** Wherever the app shows a shortcut, [read the registered binding](../../apps/desktop/src/keys/display.rs) for the action, platform and context. The same key can do different things in different places. Cmd-W closes Settings while it's open and otherwise closes the current tab.

Update the [reference catalog](../../apps/desktop/src/keys/catalog.rs) in the same change. Name each use of the action. List keys explicitly for gestures and input events without a registered action. If a shortcut competes with typing or [terminal input](../../apps/desktop/tests/ui/terminals/keys.rs), test both contexts.
