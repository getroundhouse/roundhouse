# Product spec

What the product does for the person using it, how fast, how it looks, and why, one file per area. The owner decides it, and `docs/standards/who-decides.md` says how it changes.

The desktop app is first-class on macOS, Linux and Windows, as the owner decided, and comes to them in that order.

A rule can end with *Not built*, when it's decided and not in the product yet, or *Unconfirmed*, when an agent wrote it and the owner hasn't confirmed it. A new rule takes no mark, since its PR waits for the owner's approval, and the marks go as each area is rewritten.

Each file says what a person experiences of one feature, as "Where a sentence goes" in `docs/standards/documentation.md` says, and the detail of each rule is in the tests that name it. Every rule has one, unless it's wholly *Not built* or only a person can check it, but for files not yet rewritten. A file has 500 words, not counting its screens and their captions, which `tools/policy` holds it to. One that runs past them is split where a part could be approved or dropped by itself, and only then cut. The parts go in a folder named for the area, such as `chats/tool-calls.md`, and the area's file lists them in a table like the one below. `look.md` and `components.md`, the design system's, have no limit yet. A test names a rule by its words in bold. So rewording them fails the build until each test naming the rule is changed, and no two rules in a file start with the same words.

| File | Covers |
|---|---|
| `workspaces.md` | Creating, setting up and archiving workspaces, their titles, and their pull requests |
| `chats.md` | Chats, their titles, dictating into the composer, conversation mode, which talks with the agent out loud, the agent's questions, the model picker, plan mode, the context and the account, and their keys, and a workspace's terminals in the tabs beside them |
| `diff.md` | The diff, and comments on it |
| `proposals.md` | Proposals, which ask the person to decide something too large for a question, and the proposal tab |
| `files.md` | All files, which lists every file in a workspace, and a file opened from it |
| `sidebar.md` | The sidebar |
| `hubs.md` | Pairing with and authorizing network clients |
| `mobile.md` | The iPhone app: reaching its hub, its workspaces, a chat, and how it looks |
| `home.md` | Home, which lists every workspace |
| `updates.md` | What someone sees when the app or its hub updates, or when there's no hub |
| `menus.md` | The menus, on a Mac and off it, the keys off the Mac, and the item in the menu bar that shows this Mac's hub |
| `window.md` | The window: the strip along its top, its buttons on each platform, and where it opens |
| `settings.md` | Settings, which shows in place of the workspace, and what each setting does |
| `look.md` | The design system's foundations, the rules every screen follows: how each client is designed for its device, colour, type, space and shape, layout and the pointer |
| `components.md` | The design system's components, which screens are built from: buttons, the status mark, empty states and the app icon |
| `speed.md` | How fast the desktop app has to be |

## How it looks

Each area's file shows its screens beside the rules they go with, because what a feature does and how it looks are decided together, and read together. A screen is a picture rather than words, and the owner decides the look by looking at it, in the design, as `docs/standards/design.md` says. The screens here show that what was designed is what was built. The images are kept in `screens/`, the desktop app's in that folder and the iPhone app's in `screens/phone/`, in Git LFS, as `docs/decisions/screens-in-lfs.md` says. The real app draws every screen from made-up data, and a test fails when a screen no longer matches its image, or its area's file doesn't show it, so the look can't change without someone seeing it.

Each image shows only what its screen is about, such as a sidebar, the composer, or what's in the chat, so a change shows in the images of what it changed rather than in every image of the window. A few show the whole window: those about how it's laid out, and those with a dialog, which dims all of it. The screens about what's in the chat, such as its rows and the composer, are drawn in a window wide enough that the chat's column is at its widest whatever the sidebars' widths, so widening a sidebar doesn't change them. The rest, which are as wide as the window lets them be, such as the tabs, are drawn at the size the app opens at, and a sidebar's width changes those.

A screen is confirmed when the owner has seen that it's what the design shows. One an agent adds, or changes before the owner has approved it, ends with *Unconfirmed*. Changing a confirmed screen's image needs the owner's approval, in the PR that changes it, which shows the drawing it's built from beside it.

A screen that shows a rule goes under it, in the rule's list item, with its own caption. That way each rule is read beside the pictures of what it says. A rule that describes several states has a screen for each. A screen about no one rule, such as the window before there's a project, goes on its own, after the rules it goes with. *Unconfirmed.*

`cargo run -p spec-page` draws the spec as a page for a browser, rule by rule, each beside the screens that show it, so an area is read and confirmed at one sitting, and with only what isn't confirmed if asked. A rule shows its words in bold, and the rest of it a click away, and says when it has no picture. With the rest, it lists the tests that name the rule, marking those that hold a choice the owner hasn't confirmed, so they're confirmed with the rule. It shows nothing the spec and those tests don't. It takes a screen's caption to be the paragraph right above it that starts in bold, or above the run of images it's in, and a screen with no caption shows as having none. A screen in a rule's list item, under the rule, shows beside that rule, and one on its own shows beside its caption. *Unconfirmed.*

Beside it, the same command draws the design system's page, which lays out `look.md`'s foundations and then `components.md`'s components, to look a name up by itself, its value or what it's for. Each of their tables whose caption names a type in `look`, such as `look::Space`, shows each name in it beside its own piece of the gallery's sheet of that type, cut out where the gallery drew it. The gallery keeps where it drew each name beside the sheet's image, in `screens/`, in a JSON file of the same name, and checks and accepts it with the image. The page shows nothing the spec doesn't, and it's in the app's own colours, from `look.md`'s table of them.

An image is exact about everything, including what nobody chose, such as how text is smoothed. So a GPUI upgrade or a font change can change confirmed images too, and those need approving the same way.

The design system is what screens are built from: its foundations, its components and its patterns. The foundations are the rules every screen follows, such as spacing, type and colour. They're in `look.md`, the way `speed.md` holds the bars every area meets. The components, such as buttons and the status mark, are built on them, and are in `components.md`. The patterns put components together for one purpose, such as asking for a decision. *Not built:* the patterns. A size, or any value with a name, that more than one component shares is a foundation. One that only a single component has belongs to that component, such as a button's sizes. A rule about one place in the app is in that place's file, even when it's about how it looks, such as the transcript's column in `chats.md` and the window's buttons in `window.md`.

## How a feature is designed

What a feature does and how it looks are decided together, before code, because neither can be judged without the other. `docs/standards/design.md` has how: it's drawn in the design, the owner settles it there, and it's built in the gallery and then in the app.

What was decided goes in the area's file in words, marked *Not built* until it is. The design holds what it'll look like until then, because every image here is one the app draws.
