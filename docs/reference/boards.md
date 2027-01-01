# Boards

A board is a Rust file in `design/boards/<area>/<name>.rs`. See `design/boards/components/chip-kinds.rs` for an example and `tools/board/src/outline/` for the API. `docs/standards/design.md` says which board a design belongs on.

## A board's file

```rust
use board::prelude::*;

fn of_kind(kind: ChipKind, size: ChipSize) -> Part {
    match kind {
        ChipKind::File => frame("chip", look::chip(kind, size, "crates/protocol/src/model.rs")),
        ChipKind::Folder => frame("chip", look::chip(kind, size, "crates/protocol/")),
        // … a case for each kind, so a kind added to `look` doesn't build until the board says what it draws
    }
}

pub fn chip_kinds() -> Board {
    board("Chips").status(Status::Ready).of([
        says("Every kind of chip, each in every state it has and at each size, as the app draws it at a desk."),
        section("Every kind").id("kinds").of([each(ChipKind::ALL).down(ChipSize::ALL).draws(of_kind)]),
    ])
}
```

- **The file's folder is its area of the spec,** such as `chats`, and its function is named as the file is, with `_` for each `-`. The build finds it, so a board is listed nowhere.
- **Every part is a function named for what it is,** and what a part holds is the array in `.of([…])`. So the file's indentation is the board's tree.
- **`use board::prelude::*;` brings in everything a board names:** the parts, `look`, `client_ui` and `client_transcript` for their components, and the tokens.
- **A file opens with a `//` comment, not `//!`,** since the build takes it in with `include!`.

## The parts

| Part | What it is |
|---|---|
| `board("Title")` | The board. `.status(Status::…)` is `Exploring` unless it says. It holds a `says` first, then the parts below |
| `says("…")` | One sentence of what the board, a section, a part or a question is for, first in what holds it |
| `section("Title")` | A part of the board under a rule, with its heading and what it says in a column at its left, or over what it holds when it's beside another part |
| `part("Title")` | A part of a section, under a smaller heading |
| `question("Q1", "Title")` | An open question, drawn as a small board. It holds a `says`, what the options are judged against, two to four options and one `recommend` |
| `option("id", "Title")` | One of a question's options. It holds what shows it and one `cost("…")`, which says what choosing it costs |
| `recommend("id", "…")` | The option a question recommends, by its ID, and why |
| `decided("when", "…")` | An entry of the rail's Decided log. `.name("…")` says what was decided |
| `note("id", "…")` | A note pinned to the element with that ID, with a line to it. Written straight in the board, it's drawn beside what holds that element. Anywhere else, it's drawn where it's written |
| `rail()` | Where To decide and Decided go. A board without one has the rail at its top right |
| `stack()`, `across()`, `grid(n)`, `panel()` | Written straight in the board, a column, a row or a grid of sections and questions. Unless it says otherwise, sections side by side start level, 192 points apart, and one under another are 96 apart, as sections written straight in the board are |

The rail is drawn from the board's questions and decisions, so it can't disagree with them. A question that's decided is taken off the board and leaves a `decided`. A ready board can't have a `decided`, since its log is removed as it's marked ready and the issue keeps the record. It has no rail while nothing on it is open.

## What a part shows

| What to show | How to draw it |
|---|---|
| A component in one state | Call the app's builder with plain values, as in `frame("read", client_transcript::call_line("read", Lucide::FileText, "Read the log"))` |
| A component holding other parts | `holder("error", look::banner(BannerKind::Error)).of([words("Try again.")])` |
| A foundation's values | `frame("greys", values::greys())`. Add missing values in `tools/board/src/values/` |
| An option under discussion | Name the builder by its full path, as in `frame("stop", look::on_boards::stop(size))`. Only boards may use `on_boards`, and each piece needs a board |
| The app in context | `scene("goal-steps")` shows a running goal and queued prompts above the composer |

## Drawing a scene

A board runs the scene with made-up data and actions, drawing a still picture of the app from the current checkout. It needs no saved image or prior gallery run.

- **Desktop.** A scene shows the part its definition selects. Add `.window()` for the whole window, as in `scene("goal-steps").window()`.
- **Mobile and Settings pages.** `scene("phone/goal")` shows a whole device. `scene("settings-pages/chatgpt-browser")` shows one page. Neither accepts `.window()`.
- **Crop and highlight.** `.cut(x, y, width, height)` measures points from the top left of the scene or window. Each `.ring(x, y, width, height)` marks a box relative to the top left after the cut.

On a Mac, the [board catalog](../../tools/board/src/catalog.rs) looks up scenes from both apps. The [desktop](../../tools/desktop-scenes/src/gallery/catalog.rs) and [mobile](../../tools/mobile-scenes/src/phone/catalog.rs) galleries list each app’s scenes. The desktop renderer also supplies [extra board scenes](../../tools/desktop-scenes/src/gallery/boards/) and [individual Settings pages](../../tools/desktop-scenes/src/settings.rs).

## Laying out the board

Use these parts to arrange and explain the design. The board's headings and labels are large enough to read zoomed out. App components keep their sizes from `look`.

| Part | What it is |
|---|---|
| `stack()`, `across()`, `grid(n)` | A column, a row, and rows of `n` columns |
| `panel()` | A surface, such as a card's, laid out as a stack |
| `text("…")` | Words set as `.typeset(Type::…)`, `.ink(Color::…)` and `.emphasis(true)` say. Words that explain the board rather than stand for the app's, such as a label under a picture, take one of the board's sizes with `.canvas(Canvas::…)` instead |
| `words("…")` | Words set as what they're in sets them |
| `explained("…", "…")` | A headline with its explanation beside it, over a line, such as a principle and its reason. `.of([…])` gives it a picture, where the explanation would start and level with the headline, with the headline over the explanation. Rules in a `stack()` or a `grid(n)` are one list, with every headline, explanation and picture at the same edges |
| `icon(Lucide::…)` | Any of Lucide's icons. `.size(IconSize::…)` and `.ink(…)` |
| `shape(Shape::…, Color::…)` | A `Rule`, a `Circle` or a `Square` |
| `mark(Signal::…)` | A workspace's or a chat's mark, held still. `.work(Work::…)` and `.size(Size::…)` |

A box takes `.gap`, `.pad`, `.pad_x`, `.pad_y`, `.align`, `.justify`, `.fill`, `.strength`, `.edge`, `.sides` and `.corner`. A box, a text and a part with a heading take `.width` and `.height`, as a `Length` or a whole number of points, and a sentence or a note wraps at its `.width`. `.at(x, y)` places a part out of the flow, and `.options(Arrange::…)` sets a question's options out.

**IDs let notes and commands find an element.** Pass the ID first to `question`, `option`, `frame` and `holder`. Use `.id("…")` on sections, parts, scenes, notes and layout elements. The first argument of `note` names its target. A sentence, a decision and the rail take no ID. Use `reuse("euston", row(…))` to prefix each ID from a helper with `euston.` when calling it more than once.

## A part for each value

`each(Reach::ALL).draws(controls)` draws what the helper `controls` makes once for each value, side by side, each under the value's name. So a size is seen at a desk's sizes and at a handheld's from one line. `.down(list)` before `.draws` adds a row for each value of a second list, named at its left. `.again(list)` after that draws the grid again for each value of a third list, under the value's name. There's no fourth, and with four lists the board draws the cases worth showing. `docs/standards/design.md` says which list goes where.

```rust
fn key(_: Reach, _: Input) -> Part {
    frame("key", look::key(KeyKind::Capped, "cmd-k"))
}

// In the board's function:
each(Reach::ALL).down([Input::Pointer, Input::Touch]).draws(key)
```

- **A list is a dimension's values, combinations, or a component's kinds, sizes or states.** `Reach::ALL`, `[Input::Pointer, Input::Touch]` and `Width::ALL` are dimensions' values, and `[Combination::COMPUTER, Combination::PHONE]` is two combinations. `ChipKind::ALL`, `ChipSize::ALL` and `IssueState::ALL` are a component's kinds, sizes and states. `tools/board/src/outline/each.rs` names the lists a board can draw, and one that isn't there yet is added there.
- **The helper is beside the board's function and takes one value of each list,** the column's, then the row's, then the grid's. `each` calls it again for each copy, so a state reaches the component, as `.state(state)` does for a chip. A dimension's value or a combination is `_` where the helper doesn't use it, since the copy is drawn for it whatever the helper does. That's its sizes, its rem, and how a component responds to its input.
- **Each ID the helper makes has its values' names before it,** as `reuse` puts one, so `frame("key", …)` is `desk.pointer.key`, `handheld.touch.key` and so on.
- **A question's options are a grid's columns where each shows one `each` of the same list,** such as `option("a", "44 points").of([each(Reach::ALL).draws(rows_at_44), cost("…")])`, with a helper for each option. The list's values are the rows, named at the left, so each option is beside the others at each value, at the same top. Each option's name is over its column and its cost under it, and a note pinned to what one shows is beside the question. Options that each show one `each` of different lists are refused. A question whose options show anything else sets them out as `.options(…)` says.
- **What the kit sizes from its theme is a computer's in every copy,** since the app holds one theme. That's a code field's text, a menu, a tooltip and a dialog.
- **Outside a copy, a board is drawn for a wide window,** as the desktop app's is, however big its picture is. So a part cut from it is laid out as the whole board was.

## The rules its Rust keeps

`cargo run -p boards -- check AREA/NAME` refuses a board that breaks one, each as `file:line:column`, and so do the tests of `boards`, on any machine.

- **A file holds `use` lines, the board's function and helpers.** A helper takes parameters, each a plain name or `_`, and returns a `Part`, and none calls itself. A helper that more than one board would write is a part in `tools/board` instead, as `explained` is.
- **A function's body is one expression** of calls, method calls, arrays, paths and literals. So there's no `let`, closure, `if`, loop or macro.
- **A helper may `match` on one of its parameters,** such as the kind `each` gives it. Each case names its values, with no `_`, no name that takes the rest and no `if`, and what it draws is parts. So a value added to the list doesn't build until the board says what it draws. The board's function has none.
- **A size or a colour is a token,** such as `Space::Small` or `Color::text_muted()`. A width, a height, a place, a cut, a ring and a grid's columns are the only numbers.
- **A part goes only where it's held,** and takes only its methods. IDs are unique. A note must name an existing target.
- **A question has two to four options, each with a cost, and one recommendation.**
- **Each scene name must exist.** `check` validates names on every platform without drawing the scenes.
- **The file is formatted as `rustfmt --config-path design/boards/format.toml FILE` formats it,** run from the repository's root. A sentence stays on one line however long it is, and a call, a chain and an array still break at 120 columns. Plain `rustfmt` takes minutes on a board, since it never breaks a string and the repo's settings hold a line to 120 columns.

A board's file isn't held to the 400 lines other Rust files are.

## Reading a board

A board's picture isn't committed. It's drawn from the file whenever it's looked at, and is often thousands of points tall. A picture over 2,000 pixels on a side is shrunk before an agent sees it. So read a board a part at a time, each part by its ID, never by cropping a picture. All but `check` need a Mac.

```sh
cargo run -p boards -- check AREA/NAME                   # What's wrong with it, without drawing it
cargo run -p boards -- outline AREA/NAME                 # The board as a tree. --only ID for one element's
cargo run -p boards -- look AREA/NAME ID OUT.png         # One element where it is, at its true size
cargo run -p boards -- overview AREA/NAME OUT.png        # The whole board, small, each section and question marked
cargo run -p boards -- compare AREA/NAME ID ID OUT.png   # Elements on one picture, each under its ID
cargo run -p boards -- render AREA/NAME OUT.png          # The whole board at its true size, for the owner
```

**The loop is: read the outline, look at one part, fix it, look again.**

- **`outline` prints a line for each element:** what it is, its ID, a few of its words, then its left, top, width and height in points. Under an element, a line that starts `!` says what looks wrong with it.
- **What looks wrong is** an element that runs past what holds it, words that don't fit their box, two parts that overlap, and a note's line across another part. Every drawing command prints the same warnings for what its picture shows. A board with nothing wrong prints none.
- **`look` shows the element with 32 points of what's round it,** at two pixels to a point. For one too big to read whole, it names some of what the element holds, to look at instead.
- **`overview` is for the layout and the reading order,** such as how far down the first question is. Its words are too small to read.
- **`compare` is how a question's options are judged.** The parts are side by side, or one under another where that draws them bigger, and shrunk alike only when they're more than is read whole.
- **`render` over a picture that's there says what changed:** the IDs of the elements whose pixels differ, and `OUT.changed.png`, the part of the new picture that holds them. Where most of the board moved, it names only the outermost. Where nothing changed it says so, and removes the `OUT.changed.png` of the time before.
- **`render --only ID` draws one element alone,** laid out by itself at its own size. It runs only the scenes that element shows.

## A ready board's pictures

On a Mac, run `cargo run --locked -p boards -- gallery components/cards` to check one board. Give more names after the first to check several together. The command checks the source and scene names of each named board before drawing any of them.

The board gallery checks each outermost `frame` or `holder` on a ready board against `docs/spec/screens/boards/AREA/NAME/REACH.INPUT.WIDTH/ID.png`. It takes the picture in place so the component keeps the size its surroundings give it.

- The folder names the reach, input and width, such as `handheld.touch.compact`. Outside `each`, the default is `desk.pointer.wide`.
- The gallery leaves an empty box for each `.window()` so unrelated changes elsewhere in the window don't affect the comparison. The board itself shows the window.
- A ready board with no frames still has its scenes and crops checked. A board that isn't ready should have no approved pictures.
- The command checks for unused pictures only in the named boards' folders. With `ROUNDHOUSE_UPDATE_SCREENS=1`, it updates pictures only in those folders.

After deleting or renaming a board, run `cargo test --locked -p boards gallery` to find pictures left under the old name. Run the full board gallery for shared components too. See `docs/reference/commands.md` for the other galleries and how to update pictures.
