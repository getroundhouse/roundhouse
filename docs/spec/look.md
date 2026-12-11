# Look

The foundations of the app's design system, the rules every screen follows: how each client is designed for its device, colour, type, space and shape, motion, layout and the pointer. The components built on them, such as buttons, the status mark and the app icon, are in `components.md`. A rule about one place is in that place's file, even when it's about how it looks. Each area's file shows its own screens. `crates/look` holds them in code: every colour, kind of text and corner by what it's for, every step of space, and every size a control, a bar, a row and an icon come in. The crate also holds the theme made from them, the mark, the icon, plan mode's texture, the pointing hand and the baseline text of different sizes shares.

It's meant to feel familiar to the people Roundhouse is for, and it sets itself apart with its own motif, the status mark.

## Each client

Every client is designed on purpose for the device it's on, rather than another client fitted to it. A phone isn't the desktop made smaller, and a tablet isn't a phone made bigger. What makes them one product is the same records and behaviour, the same chat, and the same look.

- **Not one scale factor,** because a device is more than a size. A phone is held closer and touched rather than pointed at, and has room for one thing at a time. So the desktop scaled up for it would be a magnified desktop, with hover where nothing hovers and three panes where one fits.
- **Not a design system for each client,** because the brand would be kept twice and drift apart, and a component that means the same thing everywhere, such as a button, would be built twice.
- **The brand is shared exactly:** the colours, the status mark, the icons, the app icon's drawing and motion.
- **The foundations are names, with a value for each reach.** A screen asks for a kind of text, a step of space, or a size of control, bar or row, and gets the value for the client it's in. Each table below gives a desk's values and a handheld's. A handheld's values are chosen for a device held in the hand, rather than worked out from a desk's. They start from the platform's own guidance, such as iOS's body text at 17 points and its 44-point bars and rows. They're settled by eye on a device. Space is the same at both, as colour and corners are, since its 4px steps already suit a phone. The exception is the room the text sets, such as between a reply's paragraphs, which grows with a handheld's text. A size takes its reach, a `look::Reach`, from where it's drawn rather than from the app, as the owner decided. So part of a window can be at another reach than the window's, which is its app's: a desk's in the desktop app, and a handheld's in the iPhone app. *Unconfirmed:* a handheld's values.
- **A component means the same on every client, and responds as its input asks.** On a touch screen a button has no tooltip, since nothing rests on it. It takes a tap over at least 44 points, as iOS asks, whatever size it's drawn at. It shows that it's pressed rather than that something is over it. A component asks the window it's drawn in for its input, a `look::Input`, which can change while the app runs. *Not built:* the tap over more than what's drawn, and the press in place of what's over it, so a handheld's large control is drawn at 44 points, for what's tapped most.
- **A component that belongs to one kind of client belongs to one value of a dimension,** as the owner decided. That way a tablet with a trackpad or a desktop window made narrow gets what fits it. A handheld's bar across the top goes by reach, a sheet and a row that opens another screen by a compact width, a tooltip and a key by a pointer, and how a hover card opens by the input. `components.md` says which dimension decides each.
- **Under touch, what's shown while the pointer rests on something opens on a tap, and what a right-click offers opens on a long press,** as the owner decided, as an iPhone's own apps do. *Not built:* a hover card in a sheet in a compact layout, as `components.md` says.
- **The transcript is the one view every client shares,** since a chat is the same everywhere. It takes its sizes from the foundations and how it's touched from the input. On a touch screen a long press on a prompt, a code block, a call or a chip opens a menu, with Copy first, as on a message in Messages. A long press on a reply selects its text, as in Notes. The owner decided both, since Apple asks that a thing have one or the other. The innermost of them takes the press, so a code block in a prompt copies its code. A call copies what it acted on, as it was written: its command, its file's path, or its files' paths, one per line. It copies its pattern, address or query, what a subagent was asked or an image was to show, what the advisor said, or a proposal's title. Any other call copies what its line says. A chip's Copy link comes before Open on GitHub. Under touch the buttons that copy under the pointer aren't drawn, and nor is the diff shown over an edit's line, since a tap opens the line to it. With a pointer, a right-click on a prompt, a code block or a call opens no menu, since its button and selecting copy it, as the owner decided. *Unconfirmed:* what a call copies. *Not built:* it's sized for a desk, and selecting a reply's text by touch.
- **Screens are never shared.** Each client lays out its own screens, for what it's used for there.
- **A layout is designed for a width, not a device.** A compact one serves a phone and a foldable that's closed, a regular one a tablet and a foldable that's open, and a wide one the desktop's sidebar, chat and changes. Each is designed on purpose for that room, and a client lays itself out again as its width changes. *Not built:* the regular layout, so the iOS app lays out a phone's at every width, an iPad's too. *Unconfirmed.*
- **A change of width shows the same things open, scrolled where they were,** such as when a foldable opens: the same workspace, chat and panel, in the new layout, with nothing opened again. *Unconfirmed.*
- **Each client's screens are in the gallery at each width it lays out, and with each input it takes,** and the tables here and in `components.md` give a value for each reach. Each foundation's values are drawn on its board, in `design/boards/foundations`, at a desk's sizes and at a handheld's. *Not built:* the components every client shares are drawn only at a desk's sizes, with a pointer.

What's drawn is drawn in a combination, which is one value of each dimension, as the owner decided. It isn't drawn for a kind of device, since one device can be several shapes. A foldable is a phone and nearly a tablet in one session, a tablet can have a trackpad attached, and a desktop window can be made narrow. A token's value is keyed by a dimension, as a size is by reach. A state of a component or a screen, such as pressed or failed, isn't a dimension.

Each dimension decides one thing, and each value comes in with the first client that uses it. *Unconfirmed.*

| Dimension | Its values | What it decides | Changes while the app runs |
|---|---|---|---|
| Reach | Handheld, Desk | The foundations' values | No: it's the device's |
| Input | Touch, Pointer | How components respond: how far a press reaches, what shows a press or what's over something, tooltips and gestures | Yes, as a trackpad is attached to a tablet |
| Width | Compact, Regular, Wide | The layout | Yes, as a foldable opens, a tablet shares its screen or a window is resized |

The few real combinations have names, as the owner decided: a computer is a desk's reach with a pointer, and a phone a handheld's with touch. They're `look::Combination::COMPUTER` and `PHONE`. Each is named for a kind of device rather than a product, since the desktop app runs on Windows and Linux too. None is named for a dimension's value, such as desk, or for an app, such as desktop. A tablet gets a name once one is real.

## Colour

Each colour means one thing.

- **The greys are one ramp,** so the steps between them look even, and they read as one set made on purpose rather than colours picked one at a time. There are eleven stops at even steps of lightness as Oklab measures it, from 0.175 to 0.304. Oklab's steps look even to the eye. All the stops are on the brand's hue at one faint chroma, 0.0105, so each is as warm as the next. Every surface, edge and grey under the pointer is a stop. The pane is the darkest and the sidebars the next. The composer and code blocks are four stops up, what's raised six, the thin edge eight, and the edge of something to use the lightest. `look::Colors` makes them from these few numbers, so tuning the palette is changing one of them.
- **Three warm near-black surfaces,** so the app reads as one calm field with a few raised things on it. The pane is `#140f0c`, the sidebar `#17120f`, and anything raised, such as a card or a popover, is `#26211e`. The composer and code blocks are `#201b18`. A prompt is a wash of the brand's copper, 18% of it over the pane, `#36251a`, so what was asked is easy to find when scrolling.
- **Two edge colours.** The thin edge that separates, around a card, along a header or between rows, is `#2d2724`. Something to use, such as the composer, a chip, a key, a field or a button that opens something, has a lighter edge, `#332d2a`, so it reads as something to use rather than as a line between two things. So does the button back down to a chat's end, which sits over the chat's text, as `chats.md` says.
- **One shadow, under what opens over the rest,** such as a card, the outline, the find bar or what a hover shows, so it reads as on top of what it covers. It's soft, so it lifts what's over the rest without drawing the eye. Its layers are black at 22.5%, 8px below and blurred by 12px, and black at 15%, 2px below and blurred by 3px. Each blur is as GPUI measures one, half what CSS calls it. What's raised in place, such as a pill or the update card, has none. A menu, a tooltip and a dialog cast it too. *Not built:* the kit draws a dialog's shadow itself, fainter.
- **A dialog dims everything behind it to 45% of its brightness,** under the shadow's black at `XStrong`, as the owner decided, so it's plainly the one thing to deal with, and what's behind it reads as out of reach. A sheet on a handheld dims what's behind it the same.
- **Three text colours, each as readable on the pane as its job needs:** foreground `#eee6e1`, muted `#b8b1ac`, and faint `#7c7671` for meta, line numbers and hints. Each is made to a contrast on the pane as APCA measures it, which judges dark colours as the eye does where WCAG 2's ratio doesn't. The foreground is at 92, where body text reads best. Muted is at 60, the least for text that's read, and faint at 30, the least for any text. They're on the greys' hue and chroma, past the lightest stop. On a lighter surface they have a little less, down to 89, 57 and 27 on something raised under the pointer. A word in a colour, such as an error's red, a link or code's colours, isn't held to a contrast, as the owner decided. So an error's words read at 46 and a comment in code at 33.
- **The main action is light on the dark, made as text is,** at a contrast on the pane, as the owner decided. That way it follows the ramp. It's `#f5eee9` at 97 at rest, and `#fffdf9` at 107 under the pointer, the lightest the greys' hue reaches. Pressed, it's `#dfd8d3` at 83.
- **Copper, `#d08a5c`, is the brand.** It's for the mark over an empty pane, the app icon, keyboard focus, the edge of a comment being written, the wash behind a prompt and, quieter, a composer that's planning, and never a status.
- **Pale copper, `#e3c0aa`, marks the chat showing,** as the line under its tab. It's the brand's copper paled toward the text until it reads at 72 on the pane, so it says where you are without reading as a status. A link is paled the same way, to 58, `#d9a380`, and to 69 under the pointer, `#e1baa1`, so the brand's tints follow it, as the owner decided.
- **A composer that's planning is in a quieter copper.** Its surface takes copper at `XSoft`, its edge is copper at `XStrong` over that, and its texture's dots are copper. It's the brand's own colour, so plan mode reads as a way of working you chose rather than a status, and its edge stays quieter than keyboard focus, which the composer also shows while files are dragged over it. `chats.md` has the texture.
- **Amber is for the card that needs you, and red means the agent stopped short.** A plan waiting to be approved is washed in amber, with its heading in amber, and a failed request's card the same in red, as `components.md` says. A question isn't a card, and neither is a request to use a tool, since each takes the composer's place, and has the thin edge colour on the pane's own surface, as `chats.md` says. Amber isn't on the mark, where the merge queue's yellow would be taken for it.
- **The diff uses the colours review tools do,** because they're about a file rather than about you or the agent: lines added and removed are green and red, and a modified file's icon is amber.
- **A file's icon is in its kind's colours,** as Catppuccin's Mocha flavour draws them, in thin lines. Editors have made them familiar. A folder's icon is the plain folder in the muted text colour, whatever it holds. So is the plain file's icon, which a file with no other icon has. They say what a file is, never how anything stands, so they sit beside a name and nowhere a status would.
- **Code is in the same colours wherever it's shown,** a diff's, a file's, a call's and a reply's code block's, so a keyword looks the same in each. They're Visual Studio's Dark+, which the people Roundhouse is for know from their editor. Each is a role, such as `code_keyword`. Only Dark+'s plain colour is left out. Plain code is in `text`, so it's as warm as the words around it, as the owner decided. `look::highlight` colours them all.
- **Code is coloured in the languages people most often have in a workspace, each read by its own grammar,** such as Terraform, Dockerfiles, Nix, XML and Haskell. Code in a language the app has no grammar for, such as OCaml, stays plain. *Unconfirmed.*
- **A pull request's state is shown in GitHub's colours,** which the people Roundhouse is for already know: green when it's open, purple when it's merged, a muted red when it's closed, and grey when it's a draft. Its green is the app's own green rather than GitHub's, as the owner decided. It's the green of what's added and what's done, so the app has one green, and the bar's words read more easily on it. The colour says what it is, whatever's in the way of merging it, as GitHub colours it. A draft that conflicts is a draft's grey on the mark and the bar, and the bar's words say what's in the way, as the owner decided.
- **The pull request's bar says what's in the way with a sign, not its colour.** An open pull request's bar is green whatever's in the way, as the owner decided. That's as its mark and its chip are, and as GitHub shows it. Before its words, a sign says what kind of thing is in the way. A red ✕, with the words in `error` too, is for what has to be fixed before it can merge: conflicts, changes requested and failed checks. A task's ring, muted, is for what it waits on, GitHub or someone else. A check shows once nothing is in the way. Work in the worktree has none, since its button says what to do. With the sidebar hidden, the header shows the same sign beside the number, as the owner decided, so a problem shows there too. A place in the merge queue is GitHub's yellow, which GitHub uses for what's waiting on it. The bar always says in words what it's waiting for, so it isn't taken for amber's turn of yours. The fan is yellow there too, and green for every other open pull request. Amber is never on the mark, so the queue's yellow isn't taken for it. `look::Work` chooses them from `look::Colors`, so a workspace's fan and the bar can't disagree. *Not built:* the ring, where the bar draws a still circle.
- **Every colour the app draws with has a name for what it's for,** so a colour means the same wherever it's drawn. Two that look alike and mean different things can change apart, such as an approval's amber and a warning's. A colour that several such names share is written once, and each takes it. They change together until one is given its own colour, as the owner decided. What's drawn takes one of them by its name, or one of them at one of seven strengths, rather than a colour by its value. A removed line's wash, for one, is `removed` at `Soft`. The app is dark only, and a light theme would be a second set of values for the same names. `look::Colors` holds them, and the kit's theme is made from them. So the kit's own parts, such as its buttons and menus, draw with the same ones. The few that only the kit's own parts draw with, such as the text on its danger button, are given where the theme is made. A file's icon and an image's pixels keep their own colours, as above. So does a label, such as a GitHub issue's: its colour is its maker's, since the colour is what the label says, as the owner decided. It's held at a lightness between 72 and 82% and a saturation of at most 75%, so a pale yellow and a dark red read alike on the pane.

**Every colour, by its name.** Each is the field of that name in `look::Colors`.

| Name | Colour | For |
|---|---|---|
| **Surfaces** | | |
| `pane` | `#140f0c` | The workspace's pane, Home's and Settings' pages, and the window's ground |
| `sidebar` | `#17120f` | The sidebars |
| `inset` | `#201b18` | What's set into a surface: the composer, a prompt waiting in the queue, a call's output, a code block |
| `raised` | `#26211e` | Anything raised, whether it opens over the rest, such as a card, a menu, a tooltip or what a hover shows, or sits in place, such as a pill, a file's header or the update card |
| `inline_code` | `#2a2421` | Behind code within a line of text, which the kit draws as its accent |
| `prompt` | `#36251a` | A prompt's bubble |
| `icon_tile_top` | `#211d1b` | The top of the app icon's tile, the icon's own colour rather than a stop on the ramp, since it's there to make the icon look right |
| **Under the pointer, pressed or chosen** | | |
| `line_hover` | `#1a1512` | A call's line under the pointer, and the compaction's |
| `raised_hover` | `#2d2724` | Something raised, under the pointer |
| `raised_pressed` | `#332d2a` | Something raised, pressed, such as the hub switcher |
| **Edges and the shadow** | | |
| `edge` | `#2d2724` | The thin edge that separates: around a card, along a header, between rows |
| `control_edge` | `#332d2a` | Something to use: the composer, a chip, a key, a field, a button that opens something, the button back down to a chat's end |
| `shadow` | `#000000` | Under what opens over the rest, faint |
| **Text** | | |
| `text` | `#eee6e1` | What to read |
| `text_muted` | `#b8b1ac` | What's secondary, and a name that needs nothing from you |
| `text_faint` | `#7c7671` | Line numbers, meta, hints, such as a field's placeholder, and a mark with no pull request |
| **Buttons** | | |
| `button` | `#201b18` | A button with an edge, such as a dialog's Cancel |
| `main` | `#f5eee9` | An area's one main action, such as Send |
| `main_hover` | `#fffdf9` | The main action under the pointer |
| `main_pressed` | `#dfd8d3` | The main action pressed |
| `on_main` | `#1a1512` | What's on the main action, and on any other light fill |
| **The brand** | | |
| `brand` | `#d08a5c` | Copper: the mark over an empty pane, the icon, keyboard focus, the caret, a comment being written, a composer that's planning |
| `current` | `#e3c0aa` | Pale copper: the line under the tab showing, and, faint, under a tab the pointer's over, and what's found |
| `link` | `#d9a380` | A link |
| `link_hover` | `#e1baa1` | A link under the pointer |
| **What happened** | | |
| `needs_you` | `#e9b24c` | The card that needs you, such as an approval |
| `warning` | `#e9b24c` | A warning, such as setup that failed |
| `done` | `#6cc488` | Something ready, or done, such as dictation's model once it's prepared |
| `stopped` | `#ee6f64` | The agent stopped short: its mark's turntable, and a turn that failed |
| `error` | `#ee6f64` | Something else that went wrong, such as a call that failed, and the mark over a pane that can't show what it's for |
| `added` | `#6cc488` | Lines and counts added to a file |
| `removed` | `#ee6f64` | Lines and counts removed from a file |
| `modified` | `#e9b24c` | A file that's changed, and what changed in an image |
| **A pull request** | | |
| `pr_open` | `#6cc488` | Open, in the green of what's added and what's done |
| `pr_merged` | `#a371f7` | Merged |
| `pr_closed` | `#b9605a` | Closed |
| `pr_draft` | `#8b949e` | A draft |
| `pr_queued` | `#d29922` | Waiting on GitHub, such as in the merge queue |
| **The window** | | |
| `windows_close` | `#c42b1c` | Windows' close button under the pointer |
| `on_windows_close` | `#ffffff` | Its glyph |
| **Code** | | |
| `code_keyword` | `#c586c0` | A keyword, such as `if` |
| `code_storage` | `#569cd6` | A built-in or declaration word, such as `self`, `u32` or `true`, a markup tag's name, and a heading |
| `code_comment` | `#608b4e` | A comment |
| `code_string` | `#d69d85` | A string |
| `code_escape` | `#e3bbab` | An escape in a string |
| `code_number` | `#b5cea8` | A number |
| `code_constant` | `#b4cea8` | A constant |
| `code_function` | `#dcdcaa` | A function's name |
| `code_type` | `#4ec9b0` | A type's name |
| `code_variable` | `#9cdcfe` | A variable, property or label |
| `code_attribute` | `#92caf4` | An attribute's name in markup or code |
| `code_tag` | `#808080` | A markup doctype |
| `code_preprocessor` | `#9b9b9b` | A preprocessor's line, such as `#include` |

**Every strength, by its name.** Each is a step in `look::Strength`, from the faintest: how much of a role shows where it's drawn over another. Every wash, edge and faded word takes one of these seven, as the owner decided, so the next one drawn is a choice among them rather than a new number, and the design has the same seven.

| Name | Strength | For |
|---|---|---|
| `XXSoft` | 6% | Under the pointer: a borderless button's wash, a menu's row and a list's row |
| `XSoft` | 9% | What's chosen in a list, and a wash: a card's, such as a plan's, a banner's, a pill's, a plain badge's, a composer's that's planning, and a change in an image's comparison |
| `Soft` | 12% | Pressed, and a stronger wash: a diff's line, a badge's, a pull request's bar, dictation's, and a limit's track |
| `Medium` | 20% | A line on a wash, such as a card's, each match of what's found, and the track of the usage ring and of the cache's mark |
| `Strong` | 30% | What's selected in text, the edge of what's washed, such as a label's or a pull request's button's, the words that changed in a diff's line, a boxed field's fill, a split diff's side with no line, the tab's line under the pointer, and the stripes over what only one image covers |
| `XStrong` | 55% | A strong edge, such as a comment's in the diff, a composer's that's planning or a change's in an image's comparison, the match being shown, and counts as they were last read |
| `XXStrong` | 75% | What's faded but still read, such as a sidebar's heading, a call's command, a changed line's number in a call, and dictation's line |

A colour faded for something other than a strength keeps its own opacity. Those are the mark's, the app icon's and plan mode's texture's own drawing, the shadow's layers and Windows' caption buttons. A terminal's faint text is one too, at half its colour, as terminals draw it. So does a part faded whole, such as a prompt waiting in the queue.

Six strengths have names, since several places draw with them. What's selected in text is `brand` at `Strong`, the most the kit lets a selection show. Every match of what's found is `current` at `Medium`, and the match being shown is `brand` at `XStrong`. The dim behind a dialog or a sheet is `shadow` at `XStrong`. A scrollbar's thumb is `text` at `Soft`, and at `Medium` under the pointer, as the owner decided. Each is a method of `look::Colors`.

## Type

- **The system font, at 14px for body text.** Secondary text is muted, at the same size or at 12px for details. At a desk, sizes in rems are measured from 16px, as the web's and the kit's are, so the kit's spacing comes out as the web's does. On a handheld a rem is what makes the kit's own text, 0.875 of a rem, body text's size, so 19.43px, and the kit's own spacing in rems grows with it, as its text does, as the owner decided. It's dense enough to watch many agents, and still easy to read. A tool call's line is at body size, since what it did is the main thing it says.
- **The app's emphasis is medium weight, and what someone wrote marks as strong, such as the agent's bold and its Markdown headings, is semibold, never bold,** as the owner chose from pictures of three ways. Medium is for what the app has stand out from what's around it, such as the title that names what a card or section is about, since bold shouts in a dense layout. Semibold lets a line the agent meant to stand out do so among the app's quieter titles, as GitHub draws Markdown's. Medium was drawn as regular until the app asked for the weight a Mac's text system finds the system font's Medium face at, and a test holds each weight to a different face. `look::Typeset::emphasis` and `look::STRONG` set them.
- **A letter is drawn as its font has it, with macOS's thickening off,** as the owner decided from pictures of both, so a weight looks the same in every colour. Left on, macOS thickens the letters it draws, and light ones most. Body text had about 30% more ink than its weight gives it, and dark text on a light button about 17% more.
- **In a list of one kind of thing, such as the workspaces in the sidebar or the chat tabs, a name's colour and weight change only for state that needs you,** such as a reply you haven't read. Which one is selected or open shows in its background or underline instead, and its name looks as it does when it isn't. Names are read side by side, so any change to one reads as news.
- **Code is in the platform's code font, at 12px:** Menlo on a Mac or an iPhone, Consolas on Windows and DejaVu Sans Mono on Linux. Where that's missing, it's the first of a few others the machine has, as the kit's theme picks it. A font named for every platform would be missing on some, where GPUI falls back to a font that isn't monospaced, and a terminal's letters would sit apart in its grid. Its size is set once, as `look::Type` has it, and given to the kit's theme from there.
- **Code's lines are 20px apart where they're read line by line, and 17px apart among the chat's prose,** as the owner chose from pictures of three ways. A file, a diff and a call's numbered lines are read one line at a time, often beside their numbers. A code block in a reply, or what a call was given and put out, is glanced at, where denser shows more. The same output is spaced the same however long it is. The terminal lays out its own grid. On a handheld, where code is 14px, they're 22px and 19px, as the owner decided. At that size iOS sets its own text 19px apart, and code read line by line is a desk's 3px further apart. `look::CodeLines` holds them.
- **Every kind of text the app sets has a name for what it's for,** so a size means the same wherever it's set, and two kinds that are the same size today, such as details and code, can change apart. What's set takes one of them by its name, rather than a font or a size by its value, and text that stands out from what's around it takes emphasis rather than a weight. `look::Type` holds them, and the kit's theme is given the rem and code's size from there, and gives code's font back, so the kit's own parts agree.
- **A kind of text takes its lines from where it's set, as it takes its weight, and a place sets them as a share of the text's size, never in pixels,** as the owner decided. That way they follow the reach as the size does. Each of a field, a menu's row, a diff or a question sets how far apart its lines are: a question's are 1.43 of body text's size, 20px at a desk and 24px on a handheld. Where nothing sets them, they're the golden ratio of the size, as GPUI spaces text, to the nearest pixel of the screen. `look::Type::lines` gives a place's lines in whole pixels, so what's as tall as a line beside it, such as a question's number, is as tall. A key's kinds have their own lines, as tall as what the key says, since it's set on its cap. What's held with it sits on the key's line. Body text on a handheld has its own lines too, 25px apart, as the owner decided. They're set on the kind, so the chat's prose, a tool call's line and every other screen share one spacing. That's a little further apart than iOS's own 22px, since a reply is read at length. It's closer than the golden ratio's 27.5px, which shows less of one. Code's lines are below.
- **What someone wrote in Markdown, such as the agent's reply, has its headings and inline code sized as shares of the text they're in,** as the owner decided, so they keep their places against it at any size. They aren't among the app's kinds of text. A heading steps down gently from 1.8 times the text at the top level, and stands out by its weight, as the rule on semibold says. Inline code is 0.875 of the text. `look::MARKDOWN_HEADINGS` and `look::INLINE_CODE` hold them, and the kit's text view takes them from there.
- **Text in different sizes or fonts along one line sits on one baseline,** as the words of a sentence do, such as the workspace header's title beside its branch, in the code font, and where that started, both smaller. Centred one by one, smaller text would ride higher than what's beside it. An icon stays centred, and so does text on a shape, such as a pill, a chip or a button, since it's the shape that's lined up. `look::LineText` sets them.

**Every kind of text, by its name.** Each is a kind in `look::Type`, at a desk at the app's scale, where a rem is 16px, and on a handheld in pixels, as iOS's own kinds of text are, in the system font or the code font. One with no weight set takes what's around it, which is regular unless it's given emphasis.

| Name | Font | Size | Weight | On a handheld | For |
|---|---|---|---|---|---|
| `PageTitle` | System | 24px | Medium | 28px | A page's name, such as each of Settings' pages: the app's largest text, since it says where you are |
| `Heading` | System | 16px | Medium | 17px | What an empty pane says is missing or went wrong, above why |
| `Body` | System | 14px | As around it | 17px | What to read: what the agent wrote, a prompt, a call's line, a row's name, and most of the rest |
| `Detail` | System | 12px | As around it | 15px | Details beside or under what to read, such as a time, a count, a hint or a heading over a list |
| `Code` | Code | 12px | As around it | 14px | Code: a command, a path, a file, or what a call put out |
| `Key` | System | 10px | As around it | 12px | What a key says, such as the `F` of Settings' `⌘ F` |
| `KeyHeld` | System | 7.5px | As around it | 9px | What's held with a key, such as Settings' `⌘`, smaller than the key that's pressed, as on the keys themselves |

**Markdown's headings and inline code, as shares of the text they're in,** at body text's size at a desk and on a handheld.

| Name | At a desk | On a handheld | Share of the text |
|---|---|---|---|
| Heading 1 | 25.2px | 30.6px | 1.8 |
| Heading 2 | 18.67px | 22.67px | 4/3 |
| Heading 3 | 15.87px | 19.27px | 17/15 |
| Heading 4 | 14px | 17px | 1 |
| Heading 5 | 13.07px | 15.87px | 14/15 |
| Heading 6 | 12.13px | 14.73px | 13/15 |
| Inline code | 12.25px | 14.88px | 0.875 |

**How far apart code's lines are, by where it's read.** Each is a kind in `look::CodeLines`.

| Name | Height | On a handheld | For |
|---|---|---|---|
| `File` | 20px | 22px | Read line by line, often beside their numbers: a file, a diff, and a call's numbered lines |
| `Chat` | 17px | 19px | Glanced at among the chat's prose: a code block in a reply, and what a call was given and put out, however long it is |

## Space and shape

### Space

- **Every space is one of six steps on a 4px grid: 4, 8, 12, 16, 24 or 32px.** A space is the room left between and around things, as a gap, a padding or a margin, to set them apart or hold them together. What belongs together is closer than what's apart, as a project's row and its workspaces are in the sidebar, closer to each other than to the next project. `look::Space` holds the steps, and what's drawn takes one by its name, rather than a length by its value. A length set for something else isn't a space, even where it's a gap, a padding or a margin. It isn't a step, and is set by what it's for instead. One that lines a thing up, such as an icon level with the middle of the line of text beside it, is set by what it lines up with. One that keeps clear of what the app doesn't lay out, such as the scrollbar's thumb or macOS's window buttons, is set by what it keeps clear of. A drawing's own space, such as the gap between the two parts of the context card's bar, is set by the drawing. The 2px around and between the buttons of the diff's switch of views is set by a regular button's height, which the switch is as tall as. The room between the paragraphs of what someone wrote, such as the agent's reply, and between a written list's items, is set by the text, as its lines are. These are three quarters of a rem and a quarter of the list's text, so they keep their places against it, as the owner decided. The room above and below a pill's and a chip's words is set by the height they share. The 2px above and below a block a rendered diff marks as changed is set by the diff, since the smallest step set a block as it was and as it is further apart. The 6px at a chip's start and between its parts is set by the chip, as `components.md` says. Settings' search is a regular field, as `components.md` says, on the grid as every field is. Its key is 16px tall at a desk, with 4px corners. The button back down to a chat's end is a 28px square, as `chats.md` says.

**Every step of space, by its name.** Each is a step in `look::Space`, from the smallest, in pixels, so a space stays as it is whatever size text is set at, and is the same on a handheld as at a desk.

| Name | Room | For |
|---|---|---|
| `XSmall` | 4px | Between a name and what's said under it, such as an account's; between the lines of one list, such as a project's row and its workspaces or Settings' pages; between the buttons on a row, such as a prompt's waiting in the queue, and Home's choices and Create in its bar; where a row of tabs starts; and around a list's rows, such as All files', Changes', Home's, the outline's and a web search's results' |
| `Small` | 8px | Between an icon or a mark and its words, such as a sidebar row's, a page's in Settings or a file's in a tree; at a sidebar row's ends and around a sidebar's list, in the app and in Settings; above and below the chat's rows; between a comment's Cancel and Save; above and below a prompt waiting in the queue or a question's option; and above a terminal's grid |
| `Medium` | 12px | Around what's in a card, such as the update card, the workspace's card or a turn's card, and between a card's parts, as `components.md` says, or a question's; at the end of every bar, as `components.md` says, and where a tab's name starts in it; at the sides of a call's block, and at the left of a terminal's grid; at the ends of a large row, such as Home's, and between what's in it; and between an account's picture, its name and what's said of it |
| `Large` | 16px | At the sides of the chat's column and under the composer; where what's in every bar starts, such as the workspace's header, the pull request's bar, the new workspace's card's and the bar under an image's comparison, as `components.md` says; around Agents' panel; between the settings on a page; and between an account's row and its menu |
| `XLarge` | 24px | Around what's in Agents' panel, and around a picture in the file viewer or an image's comparison; under a setting; between the two sides in the bar under an image's comparison's; and the least room between the two ends of a line laid out to its ends, such as a setting's name and its switch |
| `XXLarge` | 32px | At the sides of a Settings page, and between its lists, such as Agents' |

### Corners

- **Corners are 6px on controls, and 10px on cards and the composer.**
- **Every corner the app rounds has a name for what it's on,** so a corner means the same wherever it's drawn, and two that are the same size today can change apart. What's drawn takes one by its name, rather than a radius by its value. What's set across a chat's column, such as a card in the chat, a call's block or the queue, has a card's corners, as the composer it sits above does. What's set small in it, such as a prompt's bubble, a pill or a chip, has a control's. A row to choose in a list inside a card, such as the outline's, has a control's, so its corner sits inside the card's. What's round all the way, such as a bar's track or a dot, is round all the way. Every edge is 1px, drawn inside what it's around. So the room inside a part with an edge starts inside it. An edged button is 2px wider than a filled one with the same words, as the owner decided. A block a rendered diff marks as changed is rounded at its end only, with a changed block's corner, since its rule is at its start. A quote's rule, such as the one at the left of what a subagent was asked or of a block a proposal's revision changed, and the line under the tab that's showing are 2px. So is the bar beside a changed line of a diff. `look::Corner` holds the corners, and `look::EDGE`, `look::QUOTE_RULE` and `look::TAB_LINE` the widths. The kit's theme is given a control's and a card's corners from there, so the kit's own parts agree. A tooltip has a control's. A menu has a card's, with its rows a control's inside it, as `components.md` says.

**Every corner, by its name.** Each is a corner in `look::Corner`, in pixels, so a corner stays as round whatever size text is set at.

| Name | Corners | On |
|---|---|---|
| `Control` | 6px | Something to use, such as a button, a field, a switch, a row to choose in a list, as Settings' pages and the outline's are, or in a menu, and a tooltip, and what's set small beside them, in a chat's column or inside a card, such as a pill, a chip, a prompt's bubble, a prompt waiting in the queue, an attachment, a question's option or what a question's tool was given |
| `Card` | 10px | A card, and what the app draws over the rest, such as the outline, the find bar or what a hover shows, a menu, a dialog, a composer, and the question panel in its place, and what's set across a chat's column, such as a card in the chat, a call's block, the compaction's summary or the queue |
| `InlineControl` | 4px | A control about as tall as a line of text, such as Settings' key or a question's checkbox |
| `Glyph` | 2px | What's drawn a few pixels across, or as a fine line around something, such as the square in Stop, the image diff's swatch, or its outline around what changed between two images |
| `ChangedBlock` | 4px | A block a rendered diff marks as changed, such as one a proposal's revision changed, at its end only, since a quote's rule is at its start |

### Controls

- **Every control has a size for where it sits,** whether it's a button or a field. That way the controls in the same kind of place are the same size, wherever it is, and a field is as tall as the buttons beside it. Each leaves a little room at its ends, around what it says. That room is a step of space, so it's the same at both reaches, as the owner decided. A small one is set in a line of text or a row one line tall, a regular one is a bar's or a card's own control, set apart from its text, and a large one is on its own. `look::ControlSize` holds the sizes, and `components.md` says how each control takes them.

**Every size of a control, by its name.** Each is a size in `look::ControlSize`, from the smallest. What a control says, such as a button's words or what's typed in a field, is the kind of text its row says.

| Name | Tall | Room at its ends | Text | Tall on a handheld | For |
|---|---|---|---|---|---|
| `Small` | 24px | 8px | Detail | 32px | Set in a line of text or a row one line tall: a row of a list, a tab, the heading over a list, a call's line in the chat, a line of a card's text, the composer's bar, the find bar, a banner and a fold, and the window's own buttons in its corner, beside the Mac's. A switch's segments are small, so the switch, with the room around them, is as tall as a regular button |
| `Regular` | 28px | 12px | Body | 36px | A bar's own controls, along a pane's edge, such as a header's, a tab bar's, the pull request's bar's or Home's bar's, or a card's or a page's own action, set apart from its text, such as the update card's, a comment's on a diff, a setting's or a list's of accounts, and the button over the chat back to its end |
| `Large` | 32px | 16px | Body | 44px | On its own: a dialog's buttons, a menu's rows, the one thing an empty pane says to do, and what answers a card in the chat, such as approving a plan or retrying a request |

### Bars and rows

- **Every bar has a size for where it sits.** A bar reaches from one edge of a pane or a card to the other, with an edge under it. A regular bar is along the top of a pane or a card, and every one is as tall. So the bars side by side across the window line up, whichever pane each is in. Regular bars are the workspace's header, the pull request's bar and Home's bar, in the strip along the window's top, which is as tall as they are. So are both rows of tabs under them, the bar over Changes' files that sends the comments waiting, a file's path, a subagent's tab's bar, and the bar along the top of the new workspace's card. A small bar is under a bar, and says more of what that one shows, in a detail's text. One says what each side of an image's comparison is. A bar holds buttons of the bar's size, with room above and below them, at both reaches, as the owner decided. A handheld's bar across the top holds large ones, for what's tapped most, as `components.md` says. They're squares as tall as the bar. What else is called a bar, such as the find bar over the chat or the bar along the composer's bottom, isn't one of these. `look::BarSize` holds the sizes.

**Every size of a bar, by its name.** Each is a size in `look::BarSize`, from the smallest, with the edge under it.

| Name | Tall | On a handheld | For |
|---|---|---|---|
| `Small` | 32px | 40px | Under a bar, saying more of what that one shows, in a detail's text, such as what each side of an image's comparison is |
| `Regular` | 40px | 44px | Along the top of a pane or a card: the workspace's header, the pull request's bar, Home's bar, both rows of tabs, the bar over Changes' files that sends the comments waiting, a file's path, a subagent's tab's bar, and the new workspace's card's |

- **Every row of a list that's one line tall has a size for what the list is,** so the rows of the same kind of list are as tall, wherever it is. A regular row is for most lists, such as the places to go in a sidebar, and a large one is a row of a table. A small row is used sparingly: for a long list to look down, where more room would show less of it at once, such as a file tree or a chat's calls. Whatever the list, the heading over it takes a small row. So does a line on its own, set apart from a list, such as a fold among a diff's lines or the build line under the sidebar. Each holds a small button, with room above and below it. A row taller than a line, such as a prompt in the outline or in the queue, is as tall as what it says, with room above and below it. `look::RowSize` holds the sizes.

**Every size of a row, by its name.** Each is a size in `look::RowSize`, from the smallest.

| Name | Tall | On a handheld | For |
|---|---|---|---|
| `Small` | 28px | 36px | Used sparingly: a long list to look down, where more room would show less of it at once, such as a file in a tree, a call's line in the chat, or a page a search found, and whatever the list, the heading over it, and a line on its own, set apart from a list, such as a fold among a diff's lines or the build line under the sidebar |
| `Regular` | 36px | 44px | Most lists, such as the places to go in a sidebar: the sidebar's own places, its projects and their workspaces, and Settings' pages |
| `Large` | 44px | 56px | A row of a table: Home's workspaces, and the accounts in Settings' Agents and Git, which have a line between each and the next, and on a handheld, an action sheet's choices and the new workspace's repositories |

### Icons

- **Every icon has a size for where it's drawn,** so the icons in the same kind of place are the same size, wherever it is. One set among text, as one of its words, is as big as the text at the app's own scale, as the owner decided. It's small, a detail's size, among a detail's or code's text, and regular, body text's size, among body text. One that stands for what a row, a tab, a bar, a card or a call's line is, at its start, is large. It's as big as a mark beside text, since that's the place a workspace or a chat has its mark. So a file tab's icon is as big as a chat tab's mark, and a call's icon as big as the working line's mark. A button's icon is sized by the button, as its table in `components.md` says. One inside a control about as tall as a line of text, such as the check in a checkbox, is small, so it has room inside it. Each is in pixels, so an icon stays as it is whatever size text is set at. `look::IconSize` holds the sizes. What's drawn rather than an icon, such as the mark in the sidebar or a cache's mark, keeps its own size. A cache's mark is 11px across at a desk and 14px on a handheld, as it grows with the text beside it. A mark beside text and a task's ring are as big as a large icon at each reach, as the owner decided. So on a handheld too, a call's icon and the working line's mark take one place, and the words after them line up. *Not built:* the kit's own parts size their icons themselves, but for a menu's, which `components.md` sizes.

**Every size of an icon, by its name.** Each is a size in `look::IconSize`, from the smallest.

| Name | Size | On a handheld | For |
|---|---|---|---|
| `Small` | 12px | 15px | Among a detail's or code's text: a rule's across the chat, such as a compaction's, and the compaction's in the outline; the speaker that says how a reply was heard, on its turn's line; the build line's answer; a changed file's state at its row's end, and a folder's chevron, in Changes; the check in a checkbox; and the `+` that adds a comment to a diff's line, on a button as tall as the line; and a small chip's mark, beside its detail's text. Beside a small button's words |
| `Regular` | 14px | 17px | Among body text: a warning before the body text it warns of, such as an account's standing; the microphone at the start of a prompt said out loud; a project's chevron after its name; the arrow before an answer to a question, and the check on an option chosen; a file sent with a prompt waiting in the queue; a draft's pencil at a workspace's row's end; the glass in a search field; the arrow after a pull request's number; and the update card's details. Beside a regular button's words, and alone on a small or regular button, as a square, such as Send, a tab's close or closed chats |
| `Large` | 16px | 22px | Standing for what a row, a tab, a bar, a card or a call's line is, at its start: a file's or a folder's, in All files or Changes; a place's or a project's in the sidebar; a page's in Settings; an account's; a file tab's, and a subagent's, on its tab and its bar; a terminal's, on its tab; a file's card, sent with a prompt; a failed request's; and a call's kind, or the chevron that takes its place, and the robot of a subagent at work. Beside a large button's words, and alone on a large button, and on a menu's row, whether it's the row's icon or its check |

## Motion

- **What moves says where something went.** A panel slides out past its edge, a row slides to its new place and a scroll passes the rows on its way, so it's plain where each went. What comes and goes in place, such as the button back down to a chat's end, fades.
- **Motion is quick enough never to be waited for.** A panel, a row or a fade takes a fifth of a second, and a scroll three tenths, since it goes further and rows passed more quickly can't be followed by eye. What opens from something takes less, as its rule below says, since it's opened many times a day. Whatever goes from one place or value to another slows as it arrives, so its start reads as an answer and its end as settling.
- **What moves goes on from where it is,** so one turned back partway doesn't jump, and once it comes to rest it asks for no frames, so an idle window draws nothing, as `docs/standards/gpui.md` says. What follows a pointer, such as a list scrolling on under a drag, goes by the pointer rather than by a time.
- **Work's own motion goes on for as long as the work does:** the status mark's light, a task's ring and a subagent's robot. What's at work in the background goes round at one pace, `WORKING`, 3.6 seconds, so the three move together, as the owner decided. That's slower than the sweep of an agent at work, so the two aren't taken for each other.
- **Reduce Motion puts what moves where it's going at once, and holds the mark, the ring and the robot still, but what fades still fades, where it ends,** as the owner decided. A fade carries nothing across the screen, which is what the setting is for, as Apple's guidance has it. So a menu fades in over its time without coming its 4px, and a dialog without settling its 8px, while a sidebar, a list's rows and a scroll are where they're going at once. *Not built:* what fades is there at once, and on the iPhone, which never reads the setting, everything moves.
- **The kit's own parts move by `look`'s values, as they draw with its colours, type and corners,** as the owner decided, so a dialog, a tooltip, a switch and a progress bar move as the rest of the app does. *Not built:* each moves by the kit's own times and curves, and how each is to move is designed on its own, as below.
- **Waiting is drawn as a task's ring, wherever something waits,** a button that waits included, as the owner decided, so waiting looks one way, in the brand's own motion. In a button it stands in the icon's place, as wide as an icon's lines, so it's as big as the icon it stands for, as the owner chose from a picture of three ways. *Not built:* a button that waits draws the kit's spinner, and the pull request's bar a still sign.
- **Motion is a little more expressive than this in the right places,** as the owner decided, each taken case by case. Its principles and how it's done are worked out as each is designed. The places he found good options to start from are four. One is what opens over the rest, such as a menu, a hover card, a dialog or a tooltip, growing from what opened it. Another is what needs someone arriving so it's noticed, such as a plan to approve or a question in the composer's place. The last two are the mark settling when work ends, and the line under the tab that's showing sliding to the next. The first is decided for what opens from something and for a dialog, in the rules below. The rest are each designed with the part they belong to. So is an image opened from a chat, which has its thumbnail to grow from, as the owner decided. *Not built.*
- **What opens from something arrives from it and fades as it goes,** as the owner decided: a menu from its button, and a hover card, the outline's list and a tooltip from what each is for. It fades in over 150ms as it comes 4px from what opened it, so it shows where it came from. It fades out where it is over 100ms, letting the pointer through, since once it's done its job the eye is already on what's next. Both are quick, since it's opened many times a day. What opens at the pointer has nothing else to come from, so it fades in where it opens, as the owner decided. The pointer already shows where it came from. What opens at the pointer is a right-click menu, with its corner at the pointer's tip, and a tooltip on a row, a tab or a line, just under and right of the pointer. It goes as the rest do. Under touch a right-click menu opens beside what was pressed, so it comes from that. It goes the same way however it's closed, whether a row is chosen, the pointer clicks away or Escape is pressed. *Unconfirmed:* the 4px, until it's built and felt. *Not built:* each shows and goes at once, but a button's tooltip, which the kit fades in over 150ms as it moves 4px up, whichever side of its button it's on.
- **A dialog fades in as it settles 8px down, and fades out where it is,** as the owner decided, the dim behind it fading with it. It lets the pointer through as it goes, since the eye goes to what the dialog did. It mostly has nothing on screen to come from, since a menu's row or a key opens it as often as a button, but it asks something, so it arrives with a little weight. It takes a fifth of a second to arrive and 150ms to go, longer than a menu, since it opens far less often. *Unconfirmed:* the 8px, until it's built and felt. *Not built:* the kit slides it down from the window's top as it fades in, a tenth of the window's height, over 250ms on its own curve, and runs that backwards as it goes.
- **What a rest shows waits half a second, `REST`, for the pointer to rest on what it's for,** as the owner decided, so passing over something shows nothing: a tooltip and a hover card. What waits once, such as the outline's list, keeps its own wait. *Not built:* the kit's tooltips, and GPUI's, wait half a second by their own values.
- **What a click opens in the chat is open at once,** as the owner decided, whether a call's block or a thought. The line clicked stays where it is. Nothing grows, since a row that grew would lay the whole chat out again on every frame.
- **Motion is the same at both reaches.** A handheld's own motion, such as a sheet coming up from the screen's bottom, is designed with its screens, as the owner decided.

**Every motion, by its name.** Each is a time in `look::motion`, from the shortest, named for what it's for, so two that take the same time can change apart, as the owner decided. *Not built:* a menu, a hover card, a tooltip and a dialog each show and go at once, as their rules say, dictation's line fades on `PANEL`, and the room the archive button opens slides on `FADE`.

| Name | Takes | For |
|---|---|---|
| `CLOSES` | 100ms | What opened from something going, such as a menu, a hover card, the outline's list or a tooltip |
| `OPENS` | 150ms | What opens from something arriving, or where it opens at the pointer |
| `DIALOG_CLOSES` | 150ms | A dialog going, with the dim behind it |
| `PANEL` | 200ms | A panel sliding into place or away, such as a sidebar, and a row sliding to its place, such as a list's rows when their order changes, a project's workspaces folding away or a dragged project settling |
| `FADE` | 200ms | What comes and goes in place, such as the button back down to a chat's end and the archive button at a workspace's row's end |
| `DIALOG_OPENS` | 200ms | A dialog arriving, with the dim behind it |
| `SCROLL` | 300ms | A scroll that passes rows on its way, such as a chat sent back down to its end |

## Layout

- **A sidebar lists things to choose from, and what they open to is read in the workspace's pane,** as a file from Changes or All files opens in the file tab. A sidebar is too narrow for anything to read at length, such as a plan, a table or options compared side by side, and widening it far enough takes the room from the chat it would sit beside. So such things open in a tab in the pane, and never in a sidebar, even to keep them in sight of the chat.

## The pointer

- **The pointer is a hand over anything that can be pressed:** a button, a tab, a switch, a link, and a row that opens something, such as a workspace's or a file's. What can be pressed is then plain before it's pressed, even where a borderless button looks like a label until it's hovered. It's a hand whether or not a press would change anything just then, as over the tab that's already showing or Send with nothing typed, so the hand says what a thing is and doesn't flicker as its state changes. The kit's own controls, such as the button that removes an attached file and a dialog's close button, keep its arrow. *Unconfirmed.*
- **It stays an arrow over what's greyed out,** such as a button that can't be pressed yet, and over one that's waiting, so the pointer agrees with how the button looks. A switch that's greyed out has the kit's barred circle instead. *Unconfirmed.*
- **It stays an arrow over what only shows something while the pointer rests on it,** such as the context's ring, since a hand there would ask for a click that does nothing. *Unconfirmed.*
- **It's an open hand over what can be dragged to another place, such as a project's row in the sidebar, and a closed one while it's dragged,** even where a press does something too. A hand that points would say nothing of the drag. *Unconfirmed.*
- **A menu's rows keep the arrow, as the system's menus do,** since an open menu is nothing but things to click, and the row under the pointer is lit. *Unconfirmed.*
- **It's an I-beam over text that can be typed in or selected,** such as the composer and what the agent wrote, as it is everywhere else on a Mac, so it's plain that dragging there selects. *Unconfirmed.*
