# Keys

The app's keyboard shortcuts. They're written as a Mac's. On Windows and Linux, `Ctrl` takes the place of `Cmd`, so `Cmd-N` is `Ctrl-N` there.

Choose **Keyboard shortcuts…** in Help from the sidebar or menu bar, or type `shortcuts` in the [palette](../guides/search.md). Search by action or key, such as `prompt` or `Cmd-F`. Results are grouped by where the shortcut works. Press Escape to close the list.

## Hubs

Use `Ctrl` on a Mac and `Alt` on Windows and Linux. In a terminal these keys go to its program.

| Key | Action |
|---|---|
| `Ctrl-Backtick`, `Ctrl-Shift-Backtick` | Next or previous hub in the [hub switcher](../guides/connect-another-hub.md), wrapping around |
| `Ctrl-1` through `Ctrl-9`, then `Ctrl-0` | Choose a hub by position. This machine is first and `0` chooses the tenth hub |

## Workspaces

| Key | Action |
|---|---|
| `Cmd-N` | New workspace |
| `Cmd-[`, `Cmd-]` | Back to the workspace shown before, and forward again, as a browser's Back and Forward |
| `Cmd-Option-Up`, `Cmd-Option-Down` | The workspace above, and below, in the sidebar |
| `Cmd-Shift-A` | Archive the workspace |
| `Cmd-Shift-U` | Mark the workspace read, or unread again |
| `Cmd-B` | Show or hide the sidebar |
| `Cmd-Shift-B` | Show or hide the sidebar of changes |
| `Cmd-Shift-P` | Ask the agent for a pull request |

## Search

| Key | Action |
|---|---|
| `Cmd-K` | Find a workspace or run a command |
| `>` | At the start of the query, show only commands |
| `Cmd-Shift-K` | Search transcripts |
| `Cmd-Enter` | Search transcripts for the text in the palette. In a narrow window, preview the selected transcript result |
| Up, Down | Select a result |
| `Cmd-G`, `Cmd-Shift-G` | In transcript search, the next or previous matching message in this workspace |
| Enter | Open the selection |
| Escape | Back from a separate preview to results. From results, return to the palette or close search if opened directly |

## Chats

| Key | Action |
|---|---|
| `Cmd-T` | New chat |
| `Cmd-Shift-T` | New terminal, in a tab after the chats |
| `Cmd-W` | Close the chat, or the file tab, subagent tab, proposal tab or terminal while it shows |
| `Cmd-Shift-]`, `Cmd-Shift-[` | The tab after, and before |
| `Ctrl-Tab`, `Ctrl-Shift-Tab` | The tab after, and before, too |
| `Cmd-Shift-D` | Show or hide [chat diagnostics](../guides/chat-diagnostics.md) |
| `Cmd-F` | Find in the chat, or in a file's lines or a diff's while the file tab shows them |
| `Cmd-G`, `Cmd-Shift-G` | Go to the next or previous match. If the Find bar is closed, either shortcut opens it |
| `F3`, `Shift-F3` | On Windows and Linux, the next match, and the one before, too |
| `Enter`, `Shift-Enter` | In Find's bar, the next match, and the one before |
| Escape | Close Find's bar, or an image opened from the chat, or else go from the chat back to the composer |
| Up and down arrows | In the chat, a rendered Markdown file or a proposal, once you've clicked in it, scroll a line |
| `Page Up`, `Page Down` | The same, a screen at a time |
| `Home`, `End` | The same, to the start and the end. In a chat, the start is as far up as has loaded |
| `Option-Up`, `Option-Down` | Step the chat back to the prompt before, and on to the one after, a rendered Markdown file to the heading before and after, and a proposal to the part before and after. `Alt-Up` and `Alt-Down` on Windows and Linux |
| `Shift` and an arrow | Make what's selected in the chat, a rendered Markdown file or a proposal longer or shorter, a character or a line at a time, at the end you moved last |
| `Option-Shift` and left or right | The same, a word at a time. `Ctrl-Shift` on Windows and Linux |
| `Option-Shift-Up`, `Option-Shift-Down` | The same, to the start of the prompt, the heading or the part before, and the one after. `Alt-Shift` on Windows and Linux |

## A file's lines

In the file tab, once a file's lines show, or a diff's. A file's lines can be typed in, and a diff's can't, so the caret these keys move shows only in a file's. On Windows and Linux, `Ctrl` takes the place of `Cmd`.

| Key | Action |
|---|---|
| `Cmd-F` | Find in the file. `Enter` and `Cmd-G` go to the next match, `Shift-Enter` and `Cmd-Shift-G` to the one before, and Escape closes the bar |
| Escape | Close Find if it's open, or clear the highlight from a [link to one or more lines](chats/what-a-chat-shows.md#links-to-files) |
| Arrows | Move the caret a character or a line |
| `Page Up`, `Page Down` | Move it a screen |
| `Home`, `End` | Move it to the start of its line, and the end |
| `Cmd-Up`, `Cmd-Down` | Move it to the first line, and the last. `Ctrl-Home` and `Ctrl-End` on Windows and Linux |
| `Shift` and any of these | Select as it moves |
| `Cmd-A`, `Cmd-C` | Select every line, and copy what's selected |
| `Cmd-S` | Save what's typed in a file to the worktree |
| `Cmd-Z`, `Cmd-Shift-Z` | Take back what was typed, and do it again. `Ctrl-Z` and `Ctrl-Y` on Windows and Linux |

A line that wraps takes several rows, and the caret moves by row there: Up and Down go a row at a time, and `Home` and `End` go to the start and the end of the row it's on.

## A terminal

Every key typed in a terminal goes to its program, as in a terminal app, but the app's keys on `Cmd` on a Mac and on `Ctrl-Shift` on Windows and Linux, and `Ctrl-Tab` on both.

| Key | Action |
|---|---|
| `Cmd-C` | Copy what's selected. `Ctrl-Shift-C` on Windows and Linux |
| `Cmd-V` | Paste. `Ctrl-Shift-V` on Windows and Linux |
| `Cmd-A` | Select everything, the history too. `Ctrl-Shift-A` on Windows and Linux |
| `Cmd-Shift-T` | Another terminal |
| `Cmd-Left`, `Cmd-Right` | On a Mac, the start of the line, and its end, in a shell |
| `Cmd-Backspace` | On a Mac, delete back to the start of the line in bash and fish, or the whole line in zsh |
| `Option-Left`, `Option-Right` | On a Mac, back a word, and on one, in a shell |

On Windows and Linux, `Ctrl` with a letter goes to the program, as `Ctrl-W` deletes a word in a shell, so in a terminal the app's own keys take `Shift` too: `Ctrl-Shift-W` closes the terminal, `Ctrl-Shift-N` makes a new workspace and `Ctrl-Shift-Q` quits. The app's other keys go to the program there, `F10`, `Ctrl-,` and `Ctrl-B` too, so New chat, Settings, hiding the sidebar, Back, Forward and the workspace above and below are in the menus, which the button in the corner opens. `Ctrl-Shift-C`, `Ctrl-Shift-V` and `Ctrl-Shift-A` copy, paste and select all there, so Archive is in the File menu.

Stopping the agent is for a chat, so it does nothing unless the chat shows, such as while a terminal, the file tab or a subagent tab does. Find works in the chat, and in a file's lines or a diff's in the file tab.

## The model picker

In a chat or new workspace, use these keys while writing a prompt to [choose a model](../guides/choose-a-model.md).

| Key | Action |
|---|---|
| `Cmd-J` | Open the picker and focus search |
| `Cmd` and a level number | Choose the first available model at that level |
| `Cmd-Option-Left`, `Cmd-Option-Right` | Choose the next available lower or higher level |
| `Cmd-Escape` on Mac, `Ctrl-0` on Windows and Linux | Reset the model selection to the chat’s current model or the starting level for a new workspace |
| Left, Right | In **Levels**, browse the previous or next level |
| Up, Down | Highlight a choice |
| `Tab`, `Shift-Tab` | In **Models**, move between results, effort and speed |
| `Enter` | Apply the highlighted choice and return to the draft |
| Escape | Clear a search, or close the picker when search is empty |

## The composer

| Key | Action |
|---|---|
| `Enter` | Send. While the agent works, steer it |
| `Cmd-Enter` | Queue a prompt for when the agent finishes |
| `Cmd-.` | Stop the agent's turn |
| `Shift-Tab` | Turn plan mode on or off |
| `Page Up`, `Page Down` | Scroll the chat a screen, leaving what's typed as it is |
| `Option-Up`, `Option-Down` | Step the chat back to the prompt before, and on to the one after, leaving what's typed as it is |
| `Enter`, Escape | While changing a queued prompt, keep the change, or leave it as it was |
| Space, held | Once dictation is ready, dictate while it's held, after a moment |
| `Option-Space`, held | The same, at once. `Alt-Space` on Windows and Linux |
| Escape, `Option-Escape` | While dictating, stop, and put the composer back as it was. `Alt-Escape` on Windows and Linux |
| `Cmd-Shift-Space` | On a Mac, turn [conversation mode](../guides/talk-with-the-agent.md) on, where dictation is. Then Space, held, talks, and letting go sends |

## A question from the agent

On a question card in the chat, the keys apply to the card you’re answering. The composer keeps its usual shortcuts.

| Key | Action |
|---|---|
| Left and right arrows | Move between questions on the card. In an answer or note, move the cursor |
| `Cmd-Enter` | Send the answers on this card and skip any blank questions |
| `Enter` | Start a new line in an answer or note |

When a question takes the composer’s place, use these keys.

| Key | Action |
|---|---|
| A number | Choose that option |
| `0` | Type another answer |
| Left and right arrows | The question before, and after |
| `Enter` | Go to the next question without an answer, and send once there's none |
| Escape | Leave the row for typing an answer |
| `Page Up`, `Page Down` | Scroll the chat a screen |
| `Option-Up`, `Option-Down` | Step the chat back to the prompt before, and on to the one after |

## New workspace

| Key | Action |
|---|---|
| Return | Send a prompt or files |
| `Shift-Return` | A new line |
| `Shift-Tab` | Turn plan mode on or off |
| Escape | Leave New workspace and keep your draft |

## Add project

| Key | Action |
|---|---|
| Down, Up | In the search, pick the repository below, and above, in the list. Down picks the first when none is picked |
| Return | Add the checked repositories, or the highlighted one if none is checked |
| Escape | Close |

## Changes

Use these keys in the [stack of pull requests or the base picker](../guides/review-its-changes.md#choose-what-to-compare).

| Key | Action |
|---|---|
| Up, Down | Move the tip in the stack |
| `Shift-Up`, `Shift-Down` | Move the base in the stack |
| `Home` | Return to **Checkout** to include local edits |
| Up, Down | With the base picker open, preview a base in the stack |
| `Enter` | Choose the previewed base, or the first result when searching for a base |
| Escape | Cancel the base picker |

## Reviewing

| Key | Action |
|---|---|
| `Enter` | Save a comment |
| Space | Flip a changed image between Before and After |

## An image

While an image is open, from All files, a chat or a proposal.

| Key | Action |
|---|---|
| `Cmd-=` | Zoom in a step |
| `Cmd--` | Zoom out a step, as far as fitted |
| `Cmd-0` | 100%, each of the image's pixels on one of the screen's |
| `Cmd-9` | Fit the image to its tab, or to the window |
| `Cmd` and the wheel | Zoom about the pointer |

## The app

| Key | Action |
|---|---|
| `Cmd-,` | Open Settings |
| Escape | In Settings, close the panel that's open, as its Cancel does, or else go back from Settings |
| `Cmd-W` | Go back from Settings |
| `Cmd-F` | In Settings, search them |
| `Cmd-H` | On a Mac, hide Roundhouse |
| `Cmd-Option-H` | On a Mac, hide the other apps |
| `Cmd-M` | On a Mac, minimize the window |
| `Cmd-Q` | Quit, or leave Roundhouse in the menu bar on a Mac, or the system tray on Windows, while it keeps running there. Agents keep running |
| `F10` | On Windows and Linux, open the menus, or close them |

Each menu item shows its key beside it.

## Other apps

Only on a Mac, once **Dictate in other apps** is on in [Settings](settings.md), and only while Roundhouse is running.

| Key | Action |
|---|---|
| Right `Cmd`, held alone | Dictate into the field you're typing in, in any app but Roundhouse. What you said goes in when you let go. Another key pressed with it is a shortcut, and dictates nothing. See [Dictate in other apps](../guides/dictate-a-prompt.md#dictate-in-other-apps) |
