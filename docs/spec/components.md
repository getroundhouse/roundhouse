# Components

The pieces screens are built from, on the foundations the boards in `design/boards/foundations` set out: what each is, what it comes in, and how each of its states looks and what it means. Each area's file says where it uses them.

## Which clients each is for

- **A component is shared by every client unless one of the three dimensions on the Dimensions board decides it,** as the owner decided. Reach decides what only a device held in the hand has, width what's there only when there's room or there isn't, and input what only a pointer can do. So a tablet with a trackpad, or a desktop window made narrow, gets what fits it rather than what its device usually has.

| Component | Decided by | What changes |
|---|---|---|
| Buttons, toggles, switches, fields, bars, cards in the page, small things in a line, the status mark, lines, banners, empty states, the app icon | Shared | Their sizes, by reach |
| A list's row | Shared | Touch goes straight to the pressed fill. A chevron can signal a step into another screen. |
| A menu | Shared | Beside what opened it, at every width. Under touch a right-click menu opens on a long press |
| A copy button shown under the pointer | Input | Under touch, Copy is first in what a long press opens |
| A tooltip, the pointing hand, a key | Input: a pointer | Nothing under touch |
| A hover card | Input | Under touch it opens on a tap, in a sheet in a compact layout |
| A handheld's bar across the top | Reach: handheld | Every screen on a phone or a tablet has one, at any width |
| A sheet | Width: compact | A regular or wide layout opens a dialog, or a card over the rest |
| A dialog | Width: regular and wide | A compact layout opens a sheet, or the whole screen for a task of several steps |
| Tabs | Width: regular and wide | In a compact layout the screen's title opens a menu of what the tabs hold |
| A button beside what it acts on, such as a call line's Open | Width: compact | Only its icon, so what it acts on keeps the room |
| A call's line | Width: compact | Its title and what it names on the first row, cut off where they don't fit, and what follows on the rows under it |

*Not built:* a list's row washed when it's pressed under touch, rather than under the pointer, which #2883 has.

## Buttons

- **Each area has at most one main action.** Create PR, Send and Restart to update use a copper fill, a fine inner edge and light lettering or an icon. The fill lightens under the pointer and darkens on press. The edge and lettering stay the same so the label remains legible. A disabled or waiting action loses the copper fill. An action that takes its colour from a pull request keeps dark lettering.
- **A solid copper outline shows keyboard focus.** It replaces the fine edge on a main action. A dark inner line separates the outline from a red fill.
- **A pending step can be a button.** Use copper when someone needs to act. Keep the words and trailing icon on one keyboard stop with the usual borderless padding. [Buttons](../../design/boards/components/buttons.rs) shows “Waiting for approval” at rest, under the pointer, pressed and focused.
- **An ordinary button is borderless at rest.** An outline marks a button that opens something, such as a pull request. Cancel has a dark fill and an edge. The button back down to a chat's end has an edge because it sits over text.
- **A borderless or outlined button lights with a wash of the text's colour:** `text` at 6% under the pointer, 12% pressed and 9% on. A wash shows on whatever ground the button is on, whether it's the pane, the sidebar or a card. An outlined button is clear at rest, so only its edge shows.

  **The workspace's header, with the pointer on the button that hides the sidebar of changes, which fills under it.** *Unconfirmed.*

  ![A button under the pointer](screens/button-hovered.png)

- **A button that waits has a task's ring in its icon's place, as wide as an icon's lines,** so it's as big as the icon it stands for, as the owner chose from pictures of three ways. *Not built:* a button that waits draws the kit's spinner.
- **A control that's the kit's own keeps the kit's arrow,** as a Mac's buttons have, rather than the hand. *Unconfirmed.*

### Kinds

- **Every button is of a kind, for what it's for,** so two buttons that do the same kind of thing look the same, wherever they are. `look::ButtonKind` holds the kinds. A kind says everything about how a button looks but its size and its state, so a button's look is one of the names below, rather than a colour chosen where it's drawn. A Copy button is drawn by the kit, as below. *Unconfirmed.*

- **An irreversible action takes the main action's place and uses dark text on red.** Examples include disconnecting an account, removing a GitHub app and quitting with an unsent message. Archiving a workspace can be undone, so it uses the usual main action. Like a pull request's coloured action, the red fill takes a wash of `text` at `XXSoft` on hover and `pane` at `Soft` on press.

**Every kind of button, by its name.** Each is a kind in `look::ButtonKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Main` | An area's one main action, such as Create PR, Send or Restart to update. Copper with light text or an icon unless the action carries a status colour |
| `Borderless` | An ordinary button, such as the one that hides the sidebar, with the text's colour and no edge or fill at rest |
| `Quiet` | A borderless button whose words and icon are muted, among what it's beside, such as Home's choices of what to show, a row's own buttons or a project's `+` |
| `Faint` | A borderless button whose words and icon are faint, in the heading over a list, such as the sidebar's Add project, or at the window's foot, such as Help and Settings |
| `Outlined` | One that opens something, such as the pull request or a menu of choices, with an edge |
| `Edged` | An answer that isn't the main one, to what stands on its own, such as a dialog's Not now, a plan's choices or a failed request's Retry, with an edge and a dark fill |
| `Removes` | The answer that removes or forgets what can't be had back from where it's asked, such as Disconnect, Remove or Quit with something unsent, filled in the error's colour with dark text, in the main action's place |

**Regular buttons at rest, under the pointer, pressed, selected, disabled and waiting.** The gallery moves the pointer over each button and presses it to draw those states.

![Every kind of button in every state](screens/button-states.png)

### Copy buttons

- **Every Copy button has the same borderless cutout, icon and feedback,** whether it copies a prompt, code, a command, a final reply or a workspace's path, so the action is recognisable wherever it appears. It's a small control's square, 24px at a desk and 32px on a handheld, holding a small control's copy icon, 14px and 17px, at 80% opacity. A pane-coloured surround with 6px corners reaches 1px beyond it without taking layout space. The button fills under the pointer and shows a check after copying. Each area's rules say where it sits and whether it appears only on hover.

- **Read aloud, beside a finished turn's Copy, is drawn as Copy is,** in the same cutout, square and opacity, with a 14px speaker, so the two read as a pair. While it reads, it's lit as a button that's on, with a filled square for Stop, as wide as the square in Stop's icon would be. *Unconfirmed.*

**Copy in a code block and beside the finished reply, with the pointer over the code.**

![The shared Copy treatment in a code block and beside a finished reply](screens/copy-code-block.png)

### Sizes

- **Every button is one of a control's sizes, for where it sits,** as the Space and shape board has them. So the buttons in the same kind of place are the same size, wherever it is. Its words are the kind of text its size says. An icon beside them has the size of the same name. So a small button has a small icon, a regular button a regular one and a large button a large one. A button that's only an icon is a square, as wide as it's tall. Its icon is regular, or large on a large button. *Unconfirmed.*
- **An edged button is 2px wider than a filled one with the same words,** as the owner decided, since its edge is drawn inside it.
- **A borderless button that's in line with text or marks under it or across from it stands out past its own room,** so its words or its icon line up with them, rather than that room in from them. Examples include the arrows over a question, on the panel's edge inside, and the button that sets out Changes' files, over the marks of the rows under it. Its fill, as the pointer lights it, then reaches past them by that room. *Unconfirmed.*

## Keys

- **A key to press is shown where it's pressed, as the system it's on writes keys,** so the same key reads the same everywhere. That's Cmd on a Mac and Ctrl elsewhere, and Return as `⏎`. Escape is `Esc` everywhere, as the owner decided, since the Mac's symbol for it reads as undo. A key on its own, beside what it does, is on a small raised key, such as `⌘ F` at the end of Settings' search. It's 16px tall at a desk and 19px on a handheld, taller by as much as its text is. A key after a button's words is written as text, in the button's colour, such as Return after Create and after a comment's Comment and Save. `look::KeyKind` holds the kinds. A tooltip's key is `Plain`, in muted text. The keys in the kit's menus are drawn by the kit, written as text. *Unconfirmed.*

- **Only a client with a pointer shows keys,** as the owner decided, since an iPad's keyboard almost always comes with a trackpad, so no fourth dimension is needed for one component.

**Every kind of key, by its name.** Each is a kind in `look::KeyKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Capped` | On its own small raised key, 16px tall, with what's held smaller than the key pressed on a Mac, as on its keys, set on its own beside what it does, such as `⌘ F` at the end of Settings' search |
| `Plain` | Written as text, in the colour of what it's in, such as the Return after the words of the button it presses |

**Every kind of key, as the app draws it, with Find, Return and Shift-Tab.** *Unconfirmed.*

![Every kind of key](screens/key-kinds.png)

## Toggles

- **A toggle changes a setting in place,** such as Keep computer awake in Settings. When on, the knob sits on the right and the track takes the neutral colour of muted text. When off, the track is dark and the knob sits on the left. A disabled toggle dims and keeps the knob in place so the setting stays legible. The track measures 36 by 20px at a desk and 44 by 24px on a handheld.

  **A toggle on and off, available and disabled.**

  ![Every state of a toggle](screens/toggle-states.png)

## Switches

- **A choice of one of a few is a switch, its segments in a row, with the one chosen on,** such as the diff's views, the image comparison's and where a GitHub app is made. Each segment is a borderless button, with an icon or words, so it lights under the pointer and is on while it's chosen as any button is. `look::SwitchKind` holds the kinds, as the owner decided: one on a track, as the diff's, and one without, as the image comparison's. Where a GitHub app is made is a switch without a track rather than a pair of radios, as the owner decided, so choosing one of a few looks the same wherever it is. A track there would be the card's own colour, so it wouldn't show. How an MCP server knows you is a dropdown instead, as the owner decided.

**Every kind of switch, by its name.** Each is a kind in `look::SwitchKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Tracked` | Its segments small, on a raised track as tall as a regular button, such as the diff's views at the right end of a file's path |
| `Trackless` | Its segments regular borderless buttons, with nothing around them, such as the image comparison's or where a GitHub app is made |

**Every kind of switch, as a switch of icons and of words, with the first chosen.** *Unconfirmed.*

![Every kind of switch](screens/switch-kinds.png)

## Bars

- **What's in a bar starts 16px in, where a tab's name starts, and ends 12px in,** as the owner chose from pictures of two ways. So the bars over and under a row of tabs line up with its names. The workspace's header and a subagent's band sit over the chat's tabs, and the pull request's bar and Changes' comments over and under the sidebar's tabs. The pull request's bar, the comments and a file's path started 12px in, 4px short of the tabs' names. A row of tabs is a bar too, 4px in, so each tab's name starts 16px in. `look::bar` draws one, and moves what's in it further in where the window's buttons are over its ends. Two bars draw themselves, with a bar's room, as the owner chose from pictures. One is the bar of the new workspace's card, which has the composer's edge under it. The other is the small bar under an image's comparison, which lines up with its pictures when they're side by side. *Unconfirmed:* the 12px at the end, and what's in a bar 8px apart, and a row of tabs' 4px.
- **A row of tabs has its edge under the tabs,** rather than as a border, so the line under the one showing covers it. *Unconfirmed.*

**Every kind of bar, by its name.** Each is a kind in `look::BarKind`. *Unconfirmed.*

| Name | Starts | Ends | For |
|---|---|---|---|
| `Words` | 16px | 12px | What's said of what's under it and what's done about it, such as the workspace's header, the pull request's bar, Changes' comments, a file's path, a subagent's band and Home's bar |
| `Tabs` | 4px | 12px | A row of tabs, such as the chat's and the sidebar's |

**Every kind of bar, as the sidebar of changes stacks them: the pull request's bar, its tabs and Changes' comments.** *Unconfirmed.*

![Every kind of bar](screens/bar-kinds.png)

### A handheld's bar across the top

- **A handheld's screen has a bar across its top that names it,** as a phone's own apps do. The name is in its middle, with what goes back at its start and what's done there at its end. It's there because a screen fills the device and nothing else says where it is or how to leave. It's a regular bar, 44 points tall with the line under it, as every bar is, on the pane's surface. A button at its start or end is a square as tall as its row, 43 points. Its surface runs up under the status bar, with what it holds below that. Every screen on a phone or a tablet has one, at any width, and a desk never does, as the owner decided. A desk's window names what's showing at any width. `look::top_bar` draws one.
- **Its buttons are borderless icons, each a square as tall as the bar, 4 points in from the screen's edges,** so an icon sits about where a phone's own apps draw theirs, and a tap anywhere in the square counts. *Unconfirmed.*
- **The title is body text, emphasised, and a line under it says more in a detail's text, muted, such as a workspace's branch or how the hub's connection stands.** Both fit in the bar, with their lines 1.2 times their text's size apart, closer than text is set elsewhere. *Unconfirmed.*
- **The title stays in the bar's middle whatever is at its ends, and gives way only once it would run into them.** Then it moves off the middle towards the end with fewer buttons. Once it has no more room, it's cut short with an ellipsis. *Unconfirmed.*
- **A title that opens a choice of what the screen shows has a small chevron after it, and is pressed as a button is,** such as a workspace's title, which opens its chats. Its menu opens under it, from its middle, as a phone's own title menus do, and it stays pressed while the menu is open. *Unconfirmed.*

**Every way a top bar is used.** *Unconfirmed.*

![Every way a handheld's top bar is used](screens/phone/top-bars.png)

## Tabs

- **A tab names one of what its bar can show, and the one showing is underlined,** rather than filled. So its bar stays a row of names, as `chats.md` says of the chat tabs. The line is 2px, in the paled copper, over the bar's bottom edge. A tab's name is muted whether or not it's showing. It's stronger, in the text's colour, only when what it names needs a look, such as a reply not yet read. `look::tab` makes one, the workspace's tabs and the sidebar's All files and Changes alike.
- **The pointer over a tab that isn't showing draws its line, faint,** as the owner chose from pictures of five ways. It was chosen over a fill, a box and a brighter name. A fill made the tab under the pointer look more chosen than the one showing, and a tab that needs a look has a brighter name. The line is the paled copper at `Strong`. *Unconfirmed:* `Strong`, the step nearest the 35% it was drawn at before every strength was a step.
- **A tab's close button shows only while the pointer is over it,** at its end, hidden rather than left out, so the name doesn't move when it shows. A tab that closes has 8px at its end, where the button sits, and one that doesn't has 12px, as at its start. *Unconfirmed.*
- **A tab that's replaced rather than added to has its name in italics,** such as the file tab and the subagent tab. *Unconfirmed.*

**Every width of a tab, by its name.** Each is a width in `look::TabWidth`. *Unconfirmed.*

| Name | Width | For |
|---|---|---|
| `Even` | 200px | Every tab the same, with as much of its name as fits, so the row doesn't shift when one gets its name, such as the workspace's chats, terminals, file and subagent |
| `Fits` | Its name's | A few tabs whose names don't change, such as the sidebar's All files and Changes |

**Every width of tab: the workspace's, with a chat showing, one under the pointer, one that needs a look and a terminal, and the sidebar's, with Changes showing and All files under the pointer.** *Unconfirmed.*

![Every width of tab](screens/tab-widths.png)

## Fields

- **A field on its own has a box.** Rename and Settings search have an edge and a faint fill of `control_edge` at 30%. A bar that already frames its input, such as Home's search bar or the find bar, takes a bare field.
- **A focused box has a soft copper edge and a full copper caret.** The edge replaces the idle edge at the same width. A bare field shows the caret alone. Text selection keeps its own colour.
- **A field is as tall as the buttons beside it.** Regular and large boxes leave 12px at each end. Small boxes leave 8px. The text, selection and caret share a line height of 1.25 times the type size, centred in the box. A leading icon takes the size of a square button's icon and the colour of muted text. Bare fields keep the padding of their control size.
- **What a field says while it's empty is faint, as a hint is,** such as Search settings, as the owner decided. So is what the composer says while it's empty.
- **Keep a short correction inside the box.** Reserve room for it after the value. Keep the focus edge and the height of the field. As the value scrolls, soften only the ends where more text continues. Keep the caret and both ends of a selection clear.
- **Put a longer explanation under the field.** Use both positions only when the second line adds guidance. A warning lets the person continue. An error calls for a change. Give an assistive app the field name and the explanation together.

**Every kind of field, by its name.** Each is a kind in `look::FieldKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Boxed` | A field on its own, with a faint fill and an edge that turns soft copper on focus, as in Rename or Settings search |
| `Bare` | Set in something that frames it already, with no edge or fill, such as Home's search in its bar or the find bar's |

**Regular fields empty, filled, focused and disabled.**

![Every kind of field in every state](screens/field-states.png)

## A list's rows

**Start with [Collections](../../design/boards/patterns/collections.rs) to decide how the rows work together.** [List rows](../../design/boards/components/list-rows.rs) shows the component at each size and in each state. Check the status on each board before building.

- **Keep the strength of the highlight consistent.** Use the text colour at 6% for hover, 12% for press and 9% for selection. A disabled row gives no hover or press feedback.
- **Choose the shape from the surrounding list.** Rounded rows normally sit 4 px inside the list. The sidebar uses 8 px to align with the hub switcher. Use `framed_row(first, last)` for a list like the OAuth directory, where hover extends to the frame. Use `table_row` when the cells supply the padding, as in Machines. Both cover the adjoining dividers on hover and restore them when the pointer leaves.
- **A checkbox belongs to the whole row.** A dark check on a neutral square stays visible through the row's hover, selection and press. A copper outline shows which row has keyboard focus without changing the selection.
- **A row's room, at its ends and between what's in it, is by its size:** 8px in a small or a regular row, and 12px in a large one, a table's, so its parts read apart across a pane. A row in a tree is set in by its depth after its start. *Unconfirmed.*
- **A row that holds more than a line wraps,** such as a prompt of two lines in the outline, or a question's option with what it means under it. It's as tall as what it holds, and at least its size's height. Its room is above and below as well as at its ends, and what it holds sits at its top. *Unconfirmed.*
- **A chevron signals another level.** When the details appear beside the list, selection shows which item is open. The OAuth directory opens a separate client list even in a wide dialog.
- **Home's rows have no line between them,** since each is washed under the pointer, apart from the next. *Unconfirmed.*

**Inset rows at each size.** The first row is selected and the third is under the pointer. *Unconfirmed.*

![Every size of a list's row](screens/list-rows.png)

## Menus

- **A menu's rows are as tall as a large control, with room to read and to aim at,** as the owner decided, from pictures of four. Menus are used all over, and were among the weakest things to look at. A row's icon is a large icon, in the muted text's colour. Then come the row's words, in body text, and its key or a note, faint, at its end. A right-click menu shows no keys, though, as below. A label over some rows is as tall as a row, in the muted text's colour. A thin line separates groups of rows. *Unconfirmed:* the room at each end of a row, 12px, and between its icon and its words, 8px.
- **A row has an icon where it tells that row from the others in its menu,** such as Rename's pencil beside Archive's box, or what a row names, such as a hub's machine. Where every row does the same, such as closed chats', which each reopen a chat, none has one, since the same icon on each would tell none apart, and what the menu is for is said by what opens it. *Unconfirmed.*
- **A row that's chosen has a check at its very end, after its key or its note, and only that row makes room for it,** as the owner decided. So the rows that can't be chosen, such as the hub switcher's Pair and Connect, start where the rest do. A note, such as a hub's address, sits at the menu's edge until its row is chosen. The check is a large icon, in the text's colour.
- **A menu is what opens over the rest, with a card's corners, the one thin edge and the one shadow,** and its rows sit 4px in from its edge, with a control's corners, so they follow the menu's. *Unconfirmed.*
- **The row under the pointer, or chosen with the keyboard, is washed as a borderless button is,** `text` at 6%, as the owner decided. So it shows on the menu as a button's wash does on whatever it's on. It replaced the grey a step above the menu, which barely showed.
- **A menu's rows have the arrow, as the system's menus do,** since an open menu is nothing but things to click, and the row under the pointer is lit. *Unconfirmed.*
- **A note at a row's end says something about what the row names, and its kind says its colour.** It's in a detail's text. A detail is faint, such as a hub's address or how long ago a chat was closed. How many need a look is in the text's colour and stronger, and what went wrong in the error's colour. A row's words are cut short where they're long, so its note stays. `look::NoteKind` holds the kinds. *Unconfirmed.*
- **A long menu to choose from scrolls once it's taller than half the window, or 450px, and opens on the row that's chosen,** as dictation's 26 languages do. So it never runs off the window, and what's chosen shows as it opens. *Unconfirmed.*
- **Every menu is filled with `look`'s rows,** so none draws its own row, such as the hub switcher's and closed chats' once did. *Unconfirmed.*
- **A menu is a menu on every client and at every width, beside what opened it,** as the owner decided, as Apple asks, rather than a sheet on a phone, which is for a task. One that drops from a button sits under it, or over it near the screen's bottom. On a handheld its rows are 44 points tall, a large control's height there.
- **A right-click menu opens with its corner at the pointer's tip.**
- **Under touch, a right-click menu opens on a long press, as a context menu,** as an iPhone's context menus do, as the owner decided. What was pressed lifts over the dimmed screen, with its menu beside it. The screen dims around what was pressed. The menu opens under it, at its start, or over it in the screen's lower half, so it isn't pushed up over what was pressed. A tap anywhere else only closes the menu. On selectable text a long press selects instead. *Not built:* selecting a reply's text by touch.
- **Shift-F10 opens the right-click menu of what has the keyboard's focus, at its bottom start corner,** as on Windows and Linux, and in a Mac's keyboard navigation, so a right-click menu can be reached without a pointer. In a terminal it's the program's, as its other keys are. *Unconfirmed.*
- **A right-click menu shows no keys,** as the owner decided, as Apple asks, since the menu is itself a shortcut. Each key is shown in the menu bar's menus, the menu button's on Windows and Linux, and tooltips.
- **On a handheld, a row that removes something comes last, in red, and asks first, in a sheet of choices along the screen's bottom,** as an iPhone's own menus do. The owner decided this for Archive on a phone, which can't bring a workspace back. The desktop's menus don't ask, and archiving there refuses only when it would lose work.

  **A handheld's menus: a row that removes something, last, in red, and rows to choose one of, under a label.** *Unconfirmed.*

  ![A handheld's menus](screens/phone/menus.png)

- **What a right-click menu offers can mostly be done another way too, so someone who never right-clicks misses little,** as the owner decided, since nothing on screen says a menu is there. It's a leaning, not a law: a small convenience on something in view, such as marking a workspace read, can be only in its menu.
- **Everything the app draws as a thing it knows has a right-click menu, every chip and every row,** as the owner decided. So once someone has found one, they'll try the rest, as a sidebar's row is expected to have one. The owner made two exceptions, a subagent's chip and an MCP server's, whose menus would hold one row that repeats the click, or none. *Not built:* the menus of a text file's chip in a prompt and of rows in the palette, Settings and dialogs, and on a handheld, an image's and a link's.
- **In a workspace on another machine, a file's menu leaves out Show in Finder and Open in default app,** rather than showing them off, as the owner decided. This computer can't reach the files.

**Every kind of note at a menu's row's end, by its name.** Each is a kind in `look::NoteKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Detail` | Something to know about what the row names, faint, such as a hub's address or how long ago a chat was closed |
| `Count` | How many need a look, in the text's colour and stronger, such as the workspaces on another hub |
| `Failure` | What went wrong, in the error's colour, such as a hub that can't be reached |

**Every kind of row, a shorter menu, and each kind of note.** The rows are an icon and a key, an icon, one that's off, a label over rows to choose one of, the one chosen checked, and a note. The pointer is on Rename… in the shorter menu. *Unconfirmed.*

![Every kind of menu row](screens/menu-rows.png)

## Dialogs

- **Every dialog is laid out the same,** as the owner decided, from pictures of four: on the pane's colour, with a card's corners and the one thin edge, 24px in from its edge all round. Its title is a heading, with what it says under it in muted text, then what's in it, such as a field, 16px under, and its answers along its foot, at its end, with the one that confirms last. Anything else at its foot, such as a link to read more, is at the foot's start. It has no close button, since its answers, Escape and a click outside it close it. *Unconfirmed:* 4px between its title and what it says, and 16px between what's in it and its foot.

  **The selected workspace name, Cancel and Rename.**

  ![Renaming a workspace](screens/rename.png)

  **Asking before restarting now: what it says, Not now and Restart now.** *Unconfirmed.*

  ![Asking before restarting now](screens/finish-update-question.png)

- **The app asks and tells in its own dialogs, never in the system's alert,** as the owner decided, so each looks and answers like the rest of the app. The dialogs cover disconnecting an account, removing a GitHub app, quitting, archiving anyway, and closing or moving a chat whose agent is working. They also cover what went wrong deleting dictation's model or saving settings, and About Roundhouse. The system's own windows for choosing a file stay.
- **Enter confirms a dialog, as its last answer does, and Escape closes it, as Cancel does.** A dialog that asks before stopping or losing something is the exception. There Enter keeps things as they are, as Escape does, so a key pressed without reading loses nothing. A dialog that can't be confirmed yet, such as a rename with nothing typed, stays open. *Unconfirmed.*
- **A dialog takes the focus to its first control as it opens, without drawing that control's focus ring until the keyboard is used,** as the owner decided. So a screen reader and the keyboard start inside the dialog, while one opened with the pointer shows no ring. A field has no ring, and shows the keyboard whenever it's typed in, as the rule on a field with the keyboard says. *Unconfirmed:* that a button anywhere draws its ring only once the keyboard has been used, so a clicked button shows none, as on a Mac, and that a dialog opened from a shortcut shows the ring at once.
- **A dialog that's only what's in it draws all of itself,** with the one shadow a dialog has. The new workspace's composer is one, in the composer's fill and corners. An image opened from a chat or a proposal is another: a panel as big as the window allows, on the inset colour, with a thin edge and a card's corners, holding a bar and the image. A click on the image closes it. *Unconfirmed.*
- **A dialog dims everything behind it to 45% of its brightness,** under the shadow's black at `XStrong`, as the owner decided, so it's plainly the one thing to deal with, and what's behind it reads as out of reach. *Not built:* the kit draws a dialog's shadow itself, fainter than the one shadow.
- **A dialog is as wide as what it holds needs, of three widths,** unless the window is narrower. `look::DialogWidth` holds them. *Unconfirmed.*

**Every width of dialog, by its name.** Each is a width in `look::DialogWidth`. *Unconfirmed.*

| Name | Width | For |
|---|---|---|
| `Small` | 360px | A question and its answers, with nothing in it, such as closing a chat whose agent is working |
| `Regular` | 448px | What most dialogs hold: a field, a line or two and its answers, such as renaming a chat |
| `Wide` | 512px | What runs across a line to itself, or three answers, such as sharing the hub's link |

**Every width of dialog, with a dialog of each: a question, one whose answer removes, and sharing the hub's link.** *Unconfirmed.*

![Every width of dialog](screens/dialog-widths.png)

## Sheets

- **In a compact layout, a sheet comes up from the bottom of the screen, for a task or for what a card over the rest says in a wider one.** It comes up over what it dims, where a thumb reaches it. It holds what a dialog holds, such as a comment on a line, or what a hover card says, such as a chat's usage. Only a compact layout has one, as the owner decided, as Apple's own rule for an iPhone is. A menu stays a menu, as Menus says. A sheet is filled as what opens over the rest is, and as wide as the screen, with a card's corners at its top and the one thin edge over it. It's as tall as what it holds, up to the screen, past which what it holds scrolls. `look::sheet` draws one.
- **A short bar at its top says it can be put away, and a tap on what it dims puts it away,** as a phone's own sheets do. The bar is 36 by 5 points, in the colour of a control's edge. What's under a sheet can't be pressed until it's gone. *Unconfirmed.*
- **A sheet dims what's behind it as a dialog does,** and how it comes up and goes is designed with a handheld's screens, as the owner decided.
- **Its title is body text, emphasised, in its middle, with a line under it,** and a sheet whose rows say enough has none. *Unconfirmed.*
- **Its surface runs down under the home indicator, with what it holds above that.** *Unconfirmed.*
- **What's chosen from in a sheet is a list's rows, of a regular size,** such as the ways to connect a GitHub account, with a line between groups. *Unconfirmed.*

**A sheet over a list: connecting a GitHub account, with its title and a row for each way, which opens it.** *Unconfirmed.*

![A handheld's sheet](screens/phone/sheet.png)

- **An action sheet asks before what removes something, on a handheld,** as iPhone apps do, such as Archive chosen from a menu. What's asked is in its middle, in a detail's text, emphasised, over the choices. The one that removes is first and in the error's colour. Each choice is a large row with its words in the middle. Cancel is apart under them, emphasised. Where putting the sheet away leaves something instead, Cancel says what, such as Wait for Wi-Fi. A tap on what it dims cancels too. It's filled as a sheet is, along the screen's bottom, clear of the home indicator. `look::action_sheet` draws one. *Unconfirmed.*

  **Archiving, asked first, over the list it was chosen from.** *Unconfirmed.*

  ![A handheld's action sheet](screens/phone/action-sheet.png)

## Tooltips

- **A tooltip says a few words about what the pointer rests on,** as the owner decided, such as what a button does, and the key that does the same, if there's one, at its end. What needs more than a line or two, such as a path, what went wrong or how something works, goes on a hover card, which follows its own rules, so a tooltip stays something read at a glance.
- **A tooltip is filled as a menu is, with a control's corners, the one thin edge and the one shadow, in a detail's text.** What's in it is 8px in from its edge at each end and 4px at the top and bottom. It wraps past 320px, so a sentence that slips in stays readable. Its key is written as text, in muted text, 12px after its words, as the owner decided.
- **A tooltip on a row, a tab or a line opens just under and right of the pointer.**
- **Every tooltip is `look`'s,** as the owner decided, so none is drawn in the kit's own look.
- **Only a pointer shows tooltips.** Under touch nothing takes their place, as Apple asks, and what one says is its control's label for VoiceOver, as the owner decided.
- **Under touch, a hover card opens on a tap on what it's about,** such as a turn's time, in a sheet in a compact layout, as the owner decided. A tap anywhere but the card puts it away, and so does another on what it's about. *Not built:* the sheet, since nothing yet tells a compact layout, so the card opens over what it's about, as at a desk.
- **A hover card that shows on the keyboard's focus stays while the focus is on what it's about or in the card.** Tab goes from what it's about to the card's buttons, then on to what comes after it, and Shift-Tab comes back. A button that goes as it's pressed leaves the focus on what the card is about. A press on the card leaves the focus where it was.
- **A button shown only while something is pointed at shows while the keyboard's focus is on it too,** and is one of Tab's stops. Under touch it always shows.
- **A hover card that says what a tooltip has no room for is a card over the rest, of the small width,** as the owner decided. What it's about is in body text and stronger. Then comes what it says, in muted detail text. A path is in code's type instead, wrapped, with the button that copies it. These cards say what went wrong updating, what the version says of another hub, and where a checkout's build was made and keeps its data.

**Every tooltip: words, words with their key, Escape, and words that run past its widest and wrap.**

![Every tooltip](screens/tooltips.png)

## Cards

- **A card's surface shows where it sits.** A hover card, workspace card or turn card opens over the page with a menu's fill, edge and shadow. A stationary panel has a softer edge than a pane divider and no shadow. A status sits two grey steps above the page or sidebar that holds it. A form can share the page when space and alignment already group its controls.
- **A transcript request uses a full-width inset with a thin edge.** Its copper icon keeps 30% of the satin shading. A failure uses a red icon. A goal keeps its status colour. A summary can sit on the inset without an edge. A card asking for an account can still use an amber wash, and a stopped request can use a red wash.
- **A prompt you send has a trace of copper and a card's corners.** The wash helps you find what you asked while scrolling through replies. The text stays at body size.
- **An ordinary card leaves 12px around and between its parts.** Related lines within a part sit 4px apart. A transcript card leaves 16px at the sides and 12px above, below and between its parts. A roomy form in Settings follows a dialog's spacing, with 24px around its contents and 16px between parts.
- **A card's heading is in body text and stronger.** At its start is the icon that stands for what the card is, such as a failed request's, muted unless the card is in a colour. After the icon comes what's said of it, such as a badge of how many times. What's said faint is at the heading's end, such as when a limit resets. Then comes a control, such as a faint ⋯ that opens a menu, centred on the heading's line without making it taller. *Unconfirmed.*
- **A card over the rest has a set width, one of two, and one in place or in the chat fills what it's set in,** as the owner decided, since nothing around one over the rest sets a width. A turn's card is as wide as what it holds, as the owner chose, since its rows are short and a set width left a gap down its middle. A width is added once a card needs one, rather than guessed at. `look::CardWidth` holds them. What's raised over the rest and isn't a card is raised the same way. The find bar and the outline's list are at a card's regular width, as the owner decided, and an edit's preview and a dragged project at other widths.

**Every kind of card, by its name.** Each is a kind in `look::CardKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Over` | What opens over what's there, filled as a menu is, with the one edge and the shadow, such as a hover card, the workspace's card, the context's or a turn's |
| `InPlace` | A panel on warm grey with a soft edge and no shadow, such as the checkout's build note or a proposal choice |
| `SidebarStatus` | A status such as Update ready, two grey steps above the sidebar with a soft edge and no shadow |
| `Inset` | A form set into the page or a transcript card, with the inset fill, one edge and no shadow |
| `Chat` | What's set in the chat's column, in a call's block's fill, with no edge, such as the compaction's summary or a plan once it's answered |
| `NeedsYou` | An amber wash and heading when the chat needs an account |
| `Stopped` | In the chat, where the agent stopped short, washed in red, with its heading in red, such as a failed request |

**Every width of a card, by its name.** Each is a width in `look::CardWidth`. *Unconfirmed.*

| Name | Width | For |
|---|---|---|
| `Content` | What it holds | Short rows over the rest that say the same each time, such as a turn's card |
| `Small` | 300px | A few lines over the rest, such as a hover card, the context's card or an account's |
| `Regular` | 380px | More over the rest, or what runs across a line to itself, such as the workspace's card or dictation's offer |
| `Fills` | What it's set in | A card in place or in the chat, as wide as the sidebar's foot, a page in Settings or the chat's column |

**Every kind of card, with what one of it holds in the app, and a card of each width.** *Unconfirmed.*

![Every kind of card, and every width](screens/card-kinds.png)

## Small things in a line

- **Five kinds of small thing sit in a line, each for one job,** as the owner decided, so what one is says what it does. A pill is a value as it was written, and a chip a thing the app knows, which opens. A badge is what's true of the thing beside it, a label a tag someone chose, and a count how many. They're told apart by their shape as well as their words: a pill is filled, a chip filled with an edge, a badge tinted and smaller, a label round, and a count bare.

### Pills

- **A pill is a value as it was written, such as a command, a search's pattern or what a web search asked.** It's filled, in code's type, with a control's corners. Like a chip, it's as tall as a small control, 24px at a desk and 32px on a handheld. What's in it is 8px in from each end, and it's cut short with an ellipsis where it has no room. It opens nothing, and is selected and copied as text. Its kind says its colours. `look::PillKind` holds the kinds. *Unconfirmed:* its room.

**Every kind of pill, by its name.** Each is a kind in `look::PillKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Plain` | A value as it was written, muted on the raised fill, such as a command, a search's pattern or what a web search asked |
| `Failure` | What went wrong, as it was said, in the error's colour on a faint fill of it, such as a call's error under its line |

**Every kind of pill, with a command and an error.** *Unconfirmed.*

![Every kind of pill](screens/pill-kinds.png)

### Chips

- **A chip is a thing the app knows, such as a file or a subagent, in one frame whatever its kind,** as the owner decided. So a line with different chips reads as one system. A chip is filled with the one edge for something to use, with a control's corners. It has its kind's mark, then its name in body text, then what's said of it. That's in code's type on the name's baseline, so the two sizes of text read as one line. It's as tall as a small control, 24px at a desk and 32px on a handheld, with 6px at its start and between its parts. The owner decided this from pictures of six, so its words have room above and below them and its parts don't crowd. The 6px is a chip's own value, rather than a space, since the smallest space crowded the mark and the name and the next was looser than it needs. A pill is as tall, so the two sit in one line. Among a paragraph's words, such as an issue a reply names, a chip is small, as the owner chose. It's 20px at a desk and 24px on a handheld, with a detail's text and a small mark, so it's shorter than a line of the paragraph and doesn't touch a chip on the line above or below. A small chip has no lines or what changed, since code's type doesn't come as small as its words. Its kind says its mark and what it shows of what it names, such as a path's last part. `look::ChipKind` holds the kinds. *Unconfirmed:* 8px at its end. *Not built:* a click that opens it, and its card on hover and its menu, but for an issue's and a pull request's chips. *Not built:* the chips for a branch and a commit, a workspace's or a chat's once it's gone, and a file's folder where two files in view share a name.
- **An issue's or a pull request's chip has its state's mark, then its number, and its title after it,** as the owner chose, so a list of several reads as what each is. The mark is in its state's colour, as GitHub draws them. The title shows where the chip is given one, muted, and is cut short with an ellipsis past 240px. Until its state is known, its mark is an open one's, muted, so it doesn't say it's open before anyone knows. *Unconfirmed:* 240px.
- **A file's chip always has the icon for its kind, and says what more there is to say of it,** as the owner decided. After its name, it shows the lines a call named, such as `model.rs :12–40`, and the lines a change added and removed, such as `model.rs +12 −3`. A deleted file's name is struck through.

**Every kind of chip, by its name.** Each is a kind in `look::ChipKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `File` | A file, named by its path: the icon for its kind, then its name, such as a call's file |
| `Folder` | A folder, named by its path: the folder's icon, then its name, such as where a search looked |
| `Subagent` | A subagent, by its kind or what it's for: the robot, then its words, such as `Explore` |
| `Server` | An MCP server a tool is from: a plug, then its name, such as `github` |
| `Site` | A site, by its address's host: a globe, then the host, such as what a fetch read |
| `Proposal` | A proposal, by its title: the split mark, then the title whole, such as on the line of the call that made it |
| `Issue` | An issue on GitHub, by its number: its state's mark, in its state's colour, then its number, such as `#1021` |
| `PullRequest` | A pull request on GitHub, by its number: its state's mark, in its state's colour, then its number |
| `WorkspaceOrChat` | A workspace or a chat, by its title: the mark the sidebar and a chat's tab show, then its title |

**Every size of a chip, by its name.** Each is a size in `look::ChipSize`, which keeps its mark and its words in proportion to how tall it is. So a small one is a regular one made smaller rather than squeezed. The owner chose this from pictures of it among a reply's words, beside one with words as big as theirs, which crowded its edges.

| Name | Height | Text | Mark | Height on a handheld |
|---|---|---|---|---|
| `Regular` | 24px | Body | Regular | 32px |
| `Small` | 20px | Detail | Small | 24px |

**Every state of an issue's chip, by its name.** Each is a state in `look::IssueState`, with the mark GitHub draws for it, in the colour of the pull request's state it's most like, as GitHub colours them. *Unconfirmed.*

| Name | Mark | Coloured as |
|---|---|---|
| `Open` | `CircleDot` | `Open` |
| `Done` | `CircleCheck` | `Merged` |
| `NotPlanned` | `CircleSlash` | `Draft` |

**Every state of a pull request's chip, by its name.** Each is a state in `look::PullRequestState`, with the mark GitHub draws for it, in the colour the sidebar's fan gives that work, so each means the same in both. One in the merge queue has an open one's mark, since it's still open and the icons have no mark for the queue, in the queue's yellow, as the bar and the sidebar show it. *Unconfirmed.*

| Name | Mark | Coloured as |
|---|---|---|
| `Open` | `GitPullRequest` | `Open` |
| `Draft` | `GitPullRequestDraft` | `Draft` |
| `Queued` | `GitPullRequest` | `Queued` |
| `Merged` | `GitMerge` | `Merged` |
| `Closed` | `GitPullRequestClosed` | `Closed` |

**The chips board, `design/boards/components/chip-kinds.rs`, has every kind of chip at each size, and an issue's and a pull request's in each state.** It also has a file's chip with the lines it's about, with what changed in it, and deleted, and one with a title, alone and among a paragraph's words. *Unconfirmed.*

### Badges and labels

- **A badge says what's true of the thing beside it, in a word or two, such as `Default` beside an account.** It's 18px tall at a desk and 22px on a handheld, a quarter taller, as its text is. It's tinted in its kind's tone, with no edge. Its words are in a detail's text and stronger. That way it reads as said of the thing rather than as another thing. It opens nothing. `look::BadgeKind` holds the kinds. *Unconfirmed:* its height at a desk, and its tints.
- **A label is a tag someone chose, such as a GitHub label, tinted in the colour they gave it.** It has an edge and a fill of that hue, faint. Its words are in that hue too, as light whatever the colour, so a pale yellow and a dark red read alike. It's as tall as a badge, and round, since its colour is theirs rather than the app's. *Unconfirmed:* its tints, and how light its words are.

**Every kind of badge, by its name.** Each is a kind in `look::BadgeKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `Plain` | Something that's simply so, muted on a faint wash of the text's colour, such as `Default` beside an account |
| `Warning` | Something to watch, in the warning's colour on a faint fill of it, such as a login that ends soon |
| `Failure` | Something that went wrong, in the colour of an agent that stopped short on a faint fill of it, such as how many times in a row a request to the model failed |

**Every kind of badge, beside what it's said of, and labels in four colours.** *Unconfirmed.*

![Every kind of badge, and labels](screens/badge-kinds.png)

### Counts

- **A count is how many, as a number in the text, never in a box,** in a detail's text, and its kind says its colour and weight. One beside text of another size, such as a tab's name, sits on its baseline. `look::CountKind` holds the kinds. *Unconfirmed.*
- **A count is written in one of two forms, in both apps, whole or shortened,** so a long count reads at a glance in either. Wherever it's written out, it's whole, with a comma between each three figures, such as `1,212` files or `+48,221` lines. It's shortened where there's room for only a few figures, as a workspace's lines are in the sidebar and Home, `+37k`. So is a count of tokens, `313k`. `written_counts` writes both.
- **The lines a file gained and lost are `+12 −3`, in the added and removed colours, in code's type, 4px apart,** with a minus sign rather than a hyphen, and whichever is none left out, wherever they're drawn. *Unconfirmed.*
- **A workspace's lines in all are in medium weight, and a count of a thousand or more is shortened, such as `+37k` or `−1.2k`,** so they read at a glance down a list of names. Each workspace's row has them this way in the sidebar and Home. A count is in thousands, and from a million in millions, with a tenth below ten of either. It's cut rather than rounded, so it never reads as more than it is. Lines the hub last read some time ago, rather than keeps current, are fainter, so an old reading doesn't read as now. `look::LinesKind` holds the kinds.

**Every kind of count, by its name.** Each is a kind in `look::CountKind`. *Unconfirmed.*

| Name | For |
|---|---|
| `NeedsALook` | How many need a look, in the text's colour and stronger, such as a collapsed project's workspaces |
| `HowMany` | Only how many there are, muted, such as the files Changes lists |

**Every kind of lines added and removed, by its name.** Each is a kind in `look::LinesKind`.

| Name | For |
|---|---|
| `Plain` | A file's, or a change's of a few files, in code's weight, such as a changed file's row, a call's line or a pull request's card |
| `Workspace` | A workspace's in all, stronger and shortened, such as each workspace's row in the sidebar and Home |

**Every kind of count beside what it counts, and every kind of lines added and removed: a file's, and a workspace's, shortened, the last of them as last read.** *Unconfirmed.*

![Every kind of count](screens/count-kinds.png)

## The status mark

Every workspace and chat has a mark: a half circle of dots around a turntable, like a roundhouse seen from above. Its dots are the same distance apart along every row. Each row has four more dots than the one inside it, so the fan keeps the same pattern with any number of rows. The rows sit a little further apart than the dots in them. Every row has a dot on the middle line, so the rows line up down it. The mark is 26px wide in the sidebar, where it fills the room before a workspace's name. Beside text, in chat tabs, the working line and Home, it's as big as a large icon, as the owner decided: 16px at a desk and 22px on a handheld. So a call's icon and the working line's mark take one place. A mark that small has two rows of dots big enough to tell apart at a glance, as below. A bigger fan has as many rows as keep its dots fine. Its inner row has the fewest dots that keep it at least 2/5 of the way out to the outer row, which leaves room for the turntable. A much bigger fan, such as the brand in an empty state, has more rows rather than bigger dots. So its fine dots give it texture, and its turntable stays the same share of its width.

The mark has three layers, and each is about one thing, so several facts can show at once without competing:

| Layer | It's about | What it shows |
|---|---|---|
| The fan's colour | The work | Where the workspace's pull request stands: grey for none, then green, yellow in the merge queue, purple, muted red or a lighter grey |
| A white light over the fan | The agent | A light sweeps the fan while the agent works, keeps to the inner row once its turn has ended with something still running, and the fan fills in while the workspace is set up |
| The turntable in red | You | Red when the agent stopped short: it went away mid-turn, or its turn failed, as on a usage limit. It goes back to the fan's colour once that's dealt with, as a turn starts again |

- **A mark up to 32px wide has two rows, of 7 and 11 dots, around a turntable heavier than the big fan's,** as the owner decided on 2026-11-30. Four rows' dots are too fine to tell apart at 26px and at 16px. It keeps the fan's rule: four more dots a row, the same distance apart along both, with a dot on the middle line of each. In the sidebar, on a display with two pixels to a point, its turntable is a ring 11 pixels wide with a line of 2, around a pivot of 3. A turntable with nothing to say is the fan's colour at 0.6, as the big fan's is, so its red and its white stand out of every colour the fan has. On a handheld it has the same two rows, so the phone's marks read as the desk's and their dots are the same size. *Unconfirmed:* how they look at a handheld's sizes, 26px and 22px on a display with three pixels to a point, which `design/Components/Mark` doesn't draw.
- **A mark that small is laid out on the display's own pixels,** so every dot is the same size and the pivot is in the middle of its ring. Each dot is a whole number of pixels wide, and so are the turntable's ring, its line and its pivot. They're set around a middle that's on a pixel's centre when a dot's width is odd, and on the corner of four when it's even. On a display with two pixels to a point, the sidebar's dot is 5 pixels wide, and a dot beside text is 3. Where two rows' dots would be under 2 pixels wide, as beside text on a display with one pixel to a point, the mark has one row of seven. Where a ring would leave no clear pixel around its pivot, the turntable is a solid disc.
- **Only an agent with something running moves the mark.** Motion says something is going on there, so nothing else moves. While the agent waits on you, the fan holds still. A moving mark is redrawn on every frame of the display, as smoothly as it can show, and the system's Reduce Motion setting holds it still. Pictures of the app hold every mark still at one moment, so they come out the same every time.
- **Only the pull request changes the colour of a workspace's fan,** so the colour always means one thing, and matches the bar. Amber is never on the mark, where the merge queue's yellow would be taken for it. What's about you is on the turntable and the name, which leave the fan as it is.
- **A chat's fan is grey,** in its tab and on its working line, since a pull request belongs to the workspace, not to one of its chats. So a chat's mark says only what its agent is doing, and the workspace's mark shows the pull request.
- **The turntable shows one thing at a time:** red, then the white of something still running. *Unconfirmed.*
- **The light sweeps the whole fan only for the agent's own work:** a turn, or a subagent it left going when its turn ended. *Unconfirmed.*
- **Once a turn has ended with anything else still running, the light keeps to the inner row, beside the turntable, which is lit, and goes slower.** A command left running might end by itself, as a test run does, or be held open, as an app is, and the agent doesn't say which. So the mark claims only what's known: something is running there, and it isn't the agent. *Unconfirmed.*
- **A workspace's mark speaks for its open chat with the most going on.** `sidebar.md` has the rule.
- **A reply you haven't read isn't on the mark, and neither is a chat waiting on you.** Both mean the same to you, that it needs a look, so the name beside the mark says that one thing, as `sidebar.md` says, and the chat says which. It shows along with whatever the mark says, such as the light of something the agent left running. That reply might be the agent handing over, such as an app it opened for you to look at, so nothing on the mark hides it.
- **Plan mode's texture is drawn from the mark without keeping to its rule.** Its rows are half circles of fine dots around one centre, with a dot on the middle line of each. But they're further apart than four more dots a row would put them, so each reads as a dotted line. The dots are only about the same distance apart along every row. At the composer's size, the rule's own rows blur into an even field of dots. `chats.md` has the texture. *Unconfirmed.*
- **A background task has a ring, not a mark:** ten dots around a hub, which is the fan's turntable on its own, as wide as a mark beside text, so what follows it lines up with the working line's. The fan is for an agent, and a task isn't one. `chats.md` says when its light goes round. *Unconfirmed.*
- **A mark beside text and a task's ring are as big as a large icon at each reach,** as the owner decided. So on a handheld too, a call's icon and the working line's mark take one place, and the words after them line up.
- **A subagent at work in the background has the robot its call's line has instead, with a white light sweeping across it,** so its line reads as the call it came from and plainly says it's at work. The light stands for the agent, as it does on the fan, since a subagent is the agent's own work. It crosses the whole robot from left to right, fading at its edges, so its outline lights up as it passes, where the eyes alone are too small to show a change at a glance. It goes at the pace a ring's light goes round, so it doesn't vie with the working line. In pictures and with Reduce Motion, it holds still across the robot's face. It's as wide as the ring, so what follows it lines up too. *Unconfirmed:* how fast it goes, how wide the light is, and where it holds still.

**Every state of the mark, against each colour a pull request gives its fan, at the sidebar's size and Home's, the ring of a background task, and a subagent's robot.** A tab's mark is the `None` column at Home's size. *Unconfirmed.*

![Every state of the mark](screens/mark-states.png)

**The same on a display with one pixel to a point, with each of its pixels drawn as four.** The sidebar's mark keeps both rows there, and the mark beside text has one row of seven around a solid turntable. *Unconfirmed.*

![Every state of the mark on a display with one pixel to a point](screens/mark-states-1x.png)

## Lines

- **A line separates what's on either side of it, and is 1px in the edge's colour wherever it's drawn,** as the Colours board says of the edge that separates. It's drawn between panes, under a bar, between the sidebar's parts, under each row of Settings, between the parts of a card or a call's block, and down the guides beside a folder's files. `look::line` draws one across what it's in, and `look::Lined` one on a side of what it's set on, so no place picks its own colour or width. A line isn't the edge around something, such as a card or a field, nor the 2px rule beside a quote or under the tab showing. *Unconfirmed.*
- **A line on a card washed in a colour is in that colour, at 20%,** so it reads as part of the card rather than as a grey mark on the wash. The line over a failed request's tries is one. *Unconfirmed.*
- **A line across the chat can say what happened there in its middle,** such as a compaction, a cache that had expired or an update, with 12px between what it says and the line at each side. *Unconfirmed.*

**Every way a line is drawn: under a bar, under each of a list's rows, between a card's parts, on a washed card, and across the chat with what happened there in its middle.** *Unconfirmed.*

![Every way a line is drawn](screens/lines.png)

## Scrollbars

- **A scrollbar's thumb is `text` at `Soft`, and at `Medium` under the pointer,** as the owner decided. `look::Colors` holds both.

## Toasts

- **A toast explains an outcome someone could miss.** Use plain language that makes sense without the color of the left edge. One line can be enough. Add a quieter explanation when it helps, letting the words wrap together.
- **Center the close button beside the message.** If there’s an action to take someone back to the work, put it below the message and align the close button with the first line.
- **The desktop stack grows up from the bottom right of the window.** If a toast would cover the composer controls, lift the stack just enough to keep them within reach.
- **Show two toasts at a time**, with the newer one above. When either closes, show the next waiting outcome in order of arrival. Skip repeats for the same action and target and remove outcomes that no longer apply.
- **Let toasts expire by default.** Give each six seconds from when it appears. Pause only the one under the pointer or with keyboard focus. A persistent toast has no timer and still has a close button. Reserve it for a consequence someone can still prevent and might otherwise miss.
- **Closing a toast dismisses the message.** Keep any unfinished work and its recovery with the affected item. Remove stale actions when the task recovers.

**Every kind of toast, by its name.** Each is a kind in `look::ToastKind`.

| Name | Left edge | For |
|---|---|---|
| `Error` | `error` | Work failed and needs recovery, such as an edit that didn’t reach disk. |
| `Warning` | `warning` | Something needs attention but the work is intact, such as a blocked archive. |
| `Success` | `done` | A result worth confirming after a wait. Skip the toast if the result is already obvious. |
| `Information` | `information` | Timing or context changed and there’s nothing to fix. Use a warm gray. |

[Toasts](../../design/boards/components/toasts.rs) shows all four kinds, a longer name, a way back, the close button’s states and the stack at two window widths. [Notices](../../design/boards/patterns/notices.rs) shows where to keep recovery after the toast closes.

## Workspace setup

- **Setup shares the progress line in the desktop chat.** It follows the first prompt, or starts at the top of the chat without one. Put **View log** and **Skip setup** beside **Running setup…** as small quiet buttons.
- **Keep recovery in the same place when the agent replies.** An amber warning sign replaces the moving mark. Use **Setup failed** for a script error and **Setup didn’t finish** after a skip or interruption. **Run again** replaces **Skip setup**. Opening the log explains what the agent may be missing and shows the output below the line.

## Banners

- **Keep a banner inside the pane it describes.** Use a 9% wash and the icon in the kind’s colour. Keep the words in the text colour. All files shows a note under its tabs when it lists only some files. *Unconfirmed.*
- **Keep the window header and the space above the composer clear.** Show connection status in the hub switcher, push access beside the workspace name and the weekly reserve on the usage meter. Use a toast for an outcome someone could otherwise miss.
- **What's in a banner starts 16px in and ends 12px in, as what's in a bar does, and it's at least as tall as a small bar, 32px,** with its words in body text. Words that wrap make it taller, with its icon and its buttons at their first line, so it reads from its top. What's done about it is small borderless buttons at its end, the last out past its own room, so its words end as far in as the banner's words start. `look::banner` draws one, and `look::BannerKind` holds the kinds. *Unconfirmed.*

**Every kind of banner, by its name.** Each is a kind in `look::BannerKind`. *Unconfirmed.*

| Name | Colour | For |
|---|---|---|
| `Error` | `error` | Something went wrong, such as a change the hub refused, with a crossed circle |
| `Warning` | `warning` | Something needs attention, such as a file outside this worktree, with a warning sign |
| `Note` | `text_muted` | Something to know, which needs nothing done, such as files left out of a list, with an info sign |

**Banner colours, icons and actions.** *Unconfirmed.*

![Every kind of banner](screens/banner-kinds.png)

## Videos

- **A video is its picture over a bar, inside a thin edge with a card's corners,** as a reply and the file tab show one. The bar is as tall as a small button, with 4px over and under it, on the raised colour. It starts with Play, or Pause while it plays. Then comes where the video is of how long it is, as `0:07 / 0:12`, in a detail's muted text. Next is the track, which fills the rest, and last Expand, where the video isn't over the window already. The track is 4px tall, in the faint text's colour, filled in the text's colour as far as it's played. A click on it goes that far along the video. Before it's played, a large main Play is over the middle of its first frame. A line over its picture in place of that says what's gone wrong, such as that it couldn't be played. It's never drawn less than 240px across, so its bar has room. `look::video` draws one. *Unconfirmed.*

## Empty states

- **An empty pane shows the mark in copper, what's missing and why, and the one thing to do about it,** as a main button. The mark is 72px wide there at a desk, with five rows, and 87px on a handheld, larger by as much as the text is, with seven. What it says under its heading is muted, and wraps at 400px at a desk and 486px on a handheld, so on a phone it wraps at the screen.

  **The pane with projects and no workspace yet, which says to start one.** *Unconfirmed.*

  ![The pane before there's a workspace](screens/start-a-workspace.png)

- **A pane that can't show what it's for is laid out as an empty one, with the mark in red,** as the owner chose, from pictures of three ways and keeping it as it was. What went wrong is its heading, with why under it, muted. Then comes what to do about it, with Try again as the main button. Such as with no hub, a hub that can't be reached or that's been unpaired, and one that's on the other side of a change this app can't talk across. No hub was red words in the middle of the pane, with an outlined Try again, unlike the empty pane, and the others had no mark. Copper is the brand's colour, so it's kept for what's missing, and red says something went wrong, as it does on the status mark. `look::empty` draws both, and `look::EmptyKind` holds the kinds. *Unconfirmed.*
- **A list or a pane with nothing to show, which needs nothing done, says so in one muted line in its middle,** with 24px at its sides wherever it is. The owner chose this from pictures of three ways, rather than an icon over it or a second line saying why. Examples are a search that matches nothing, Changes before there are any, a file that's empty or can't be shown, and what's loading. Each place had its own room at the sides. `look::nothing_to_show` draws one. *Unconfirmed.*

**Every kind of empty pane, by its name.** Each is a kind in `look::EmptyKind`. *Unconfirmed.*

| Name | Mark | For |
|---|---|---|
| `Missing` | `brand` | Nothing's there yet: what's missing and the one thing to do about it, such as before there's a project or a workspace |
| `Failed` | `error` | What the pane is for can't be shown: what went wrong, why and what to do about it, such as with no hub |

**Every kind of empty pane, and a line saying there's nothing to show.** *Unconfirmed.*

![Every kind of empty pane, and nothing to show](screens/empty-kinds.png)

## The app icon

Its design is on the Brand board. How its drawings become the files each system uses:

- **macOS mostly uses the smallest drawing with at least the pixels it needs,** and shrinks it to fit, so on a Retina display each drawing covers the sizes up to half its pixels in points. The Dock is the exception: at about 55 points it uses the 256-pixel drawing.

| Pixels | Used on a Retina display | Dots in each row, inside out | Drawn |
|---|---|---|---|
| 1024 and 512 | 129 to 512 points, such as Finder's largest icons | 23, 27, 31 … 55, in nine rows | The fan's shape, 62% of the canvas wide |
| 256 | 65 to 128 points, and the Dock | 9, 13, 17, 21 | The fan's shape, 66% wide |
| 128 | 33 to 64 points | 7, 11, 15 | The fan's shape, 66% wide |
| 64 | 17 to 32 points | 7, 11, 15 | On whole pixels, with dots two pixels square and a ring |
| 32 | 16 points and under, such as a list | 5, 9 | On whole pixels, with dots two pixels square |
| 16 | Only on a display that isn't Retina, at 16 points | 4, 8 | On whole pixels, with dots one pixel square. *Unconfirmed* |

- **On whole pixels, each dot is a square far enough from the next that each keeps a pixel clear around it,** where the fan's own shape would blur. The dots are mirrored across the line between the tile's two middle pixels, so the fan sits in the middle, and where a ring would be too small to see, the turntable is only its hub. *Unconfirmed.*
- **It's an `.icns`,** because it keeps a drawing for each size. `look::app_icon` draws each style at every size, and the gallery checks each against its file in the style's iconset in `apps/desktop/icons/`. `cargo rh package` packs the app's iconset, `working.iconset`, into the `.icns` with `iconutil`.
- **On Windows it's an `.ico`, which the program carries as well as the installer,** so the app's windows and their taskbar button show it too. It holds the drawings for 16, 32, 64, 128 and 256 pixels, since an `.ico` holds none larger. `tools/package/ico.py` makes it from `working.iconset` as `apps/desktop/icons/AppIcon.ico`, which is checked in, so building needs no Python, and a test fails once it no longer matches the drawings. *Unconfirmed.*
- **The item in a Mac's menu bar is drawn by `look::template_mark`,** and the gallery checks it against its files in `apps/desktop/icons/menu-bar/`, one for a display with one pixel to a point and one for two.
