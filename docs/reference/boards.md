# Boards

How to write a design board and read its picture. A board is a Rust file in `design/boards/<area>/<name>.rs`, written in `look`'s tokens and real components, and the `boards` program draws it as that checkout's code draws it. `design/boards/components/chip-kinds.rs` is the example. `tools/board` is the library, and its `outline` module has each function's doc.

Each part's design is on one board, and `docs/standards/design.md` says which: a separate board, or the board of the feature it's part of.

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
- **`use board::prelude::*;` brings in everything a board names:** the parts, `look`, `client_ui` and `transcript` for their components, and the tokens.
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

**How a part is now is never drawn.** It's one of these:

- **`screen("request-failed")` is the gallery's approved picture of that screen,** from `docs/spec/screens`, at its true size. `screen("phone/chat")` is the iPhone's. A caption under it says "Gallery".
- **`.window()` shows the whole window the gallery drew the screen in,** before it cropped it, with an edge round it. Use it where a part is only judged with what's round it, such as where in the app a failure shows. The owner couldn't decide from the first board, whose every picture was a strip with no window.
- **`.cut(x, y, width, height)` shows only that box of a screen,** in points from its top left. A crop is enough where the choice is simple and the part is plain without its surroundings, and it keeps a question near the top of the board.
- **`.ring(x, y, width, height)` draws a ring round a box of what's shown,** to say where to look in a whole window. A screen takes several.
- **`frame("id", values::greys())` is a foundation's values,** drawn from what `look` holds as the board is drawn. `tools/board/src/values` has each one: the colours, the greys, what each made colour is set to, the strengths and the shadow, then the kinds of text, code's line spacings and Markdown's shares. It also has the spaces, the corners, the controls, the heights, the icons, the durations and the curve, the widths, and the mark with the app icon at every size. A value that isn't there yet is added there, not drawn as a gallery sheet for the board to show.
- **`each(Reach::ALL).draws(controls)` draws what a helper makes once for each value of a list,** or for each pairing of two or three lists' values, as "A part for each value" below says.
- **`frame("id", look::button(…))` is a real component in a real state,** drawn by `look`'s builder. `holder("id", look::list_row(…)).of([…])` is one that holds parts. `frame("id", transcript::call_line(…))` is one of an area's, as `docs/standards/area-components.md` says.

**What's being designed is built,** in a module named `on_boards` in the crate it would join, such as `look::on_boards`, and a board frames it as it frames any component. Nothing on a board is drawn to look like the app, as `docs/decisions/boards-show-the-app.md` says.

- **A board names each piece of `on_boards` by its path,** as `frame("id", look::on_boards::name(…))`. The policy tests refuse a piece no board names this way, and a use of `on_boards` anywhere but a board. So once a question is answered and taken off its board, the option chosen moves out of `on_boards`, and the others are deleted.
- **A screen from a build** is a gallery screen drawn with an option's change. Make the change in the checkout, have the gallery draw the screen under a name, and undo the change. `screen("settings-dictation-failed").built("red")` is then that screen as the build draws it, and takes `.window()`, `.cut(…)` and `.ring(…)` as any screen does. Its caption says "Built as red". A screen the change adds can be shown too. Its change is kept nowhere, so building it in `on_boards` instead is *Not built*.

**What lays out and explains the board,** such as a heading, a sentence, a box round what it shows or a grid's labels, is never drawn to look like a piece of the app. The board sets its headings, sentences, rules and labels in sizes larger than the app's, which `tools/board` holds, since a board is read zoomed out. What it shows of the app keeps `look`'s. It's made of these, every value a token:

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

**What a part shows takes an ID,** so a note is pinned to it and the commands below find it. A question, an option, a `frame` and a `holder` take it as their first argument. A section, a part, a screen, a note and each part above that lays out the board take it with `.id("…")`. A sentence, a decision and the rail take none. `reuse("euston", row(…))` puts `euston.` before each ID a helper makes, so a helper is called twice.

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

## Pictures the gallery draws when it's asked

A screen's window, and a screen from a build, aren't approved pictures and aren't in the repo. The gallery draws them into `.context/gallery` when it's asked, by the screens' names:

```sh
ROUNDHOUSE_WINDOWS=request-failed,retrying cargo test -p desktop --test ui gallery::windows -- --ignored
ROUNDHOUSE_BUILT=red ROUNDHOUSE_WINDOWS=settings-dictation-failed cargo test -p desktop --test ui gallery::windows -- --ignored
```

- **The first draws each screen's window from the checkout as it is.** A board that shows one the gallery hasn't drawn is refused as it's drawn, with the command that draws what's missing.
- **The second is run with an option's change made,** and draws the screen as that build crops it, and its window, under the build's name. Nothing makes the change or undoes it for you.
- **Each picture is the checkout as it was when the gallery drew it.** Every drawing command says how old the oldest is, so draw them again after the code changes.
- **`check` and the tests of `boards` need none of them,** so a board that shows one passes on any machine.

## The rules its Rust keeps

`cargo run -p boards -- check AREA/NAME` refuses a board that breaks one, each as `file:line:column`, and so do the tests of `boards`, on any machine.

- **A file holds `use` lines, the board's function and helpers.** A helper takes parameters, each a plain name or `_`, and returns a `Part`, and none calls itself. A helper that more than one board would write is a part in `tools/board` instead, as `explained` is.
- **A function's body is one expression** of calls, method calls, arrays, paths and literals. So there's no `let`, closure, `if`, loop or macro.
- **A helper may `match` on one of its parameters,** such as the kind `each` gives it, as the owner decided on 2026-12-11. Each case names its values, with no `_`, no name that takes the rest and no `if`, and what it draws is parts. So a value added to the list doesn't build until the board says what it draws. The board's function has none.
- **A size or a colour is a token,** such as `Space::Small` or `Color::text_muted()`. A width, a height, a place, a cut, a ring and a grid's columns are the only numbers.
- **A part goes only where it's held,** and takes only its methods. Each ID is on one element, and a note's ID is some element's.
- **A question has two to four options, each with a cost, and one recommendation.**
- **A screen is one the gallery has,** unless it's from a build, which may be what adds it. A component's state that's gone doesn't compile.
- **The file is formatted as `rustfmt --config-path design/boards/format.toml FILE` formats it,** run from the repository's root. A sentence stays on one line however long it is, and a call, a chain and an array still break at 120 columns. Plain `rustfmt` takes minutes on a board, since it never breaks a string and the repo's settings hold a line to 120 columns.

A board's file isn't held to the 400 lines other Rust files are.

## Reading a board

A board's picture isn't committed. It's drawn from the file whenever it's looked at, and is often thousands of points tall. A picture over 2,000 pixels on a side is shrunk before an agent sees it. So read a board a part at a time, each part by its ID, never by cropping a picture. All but `check` need a Mac, and a checkout that has fetched the screens' images with `git lfs pull`.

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
- **`render --only ID` draws one element alone,** laid out by itself at its own size. It reads only the pictures that element shows, so a part with no window in it is drawn in a checkout where the gallery hasn't drawn the board's windows.

A picture's true size is two pixels to a point, as the gallery's pictures are, so a screen on a board is its approved image pixel for pixel.

## A ready board's pictures

Each real component a ready board frames is held to its approved picture, `docs/spec/screens/boards/AREA/NAME/REACH.INPUT.WIDTH/ID.png`, so a change to how one looks fails until it's accepted, and its PR shows it.

```sh
cargo test -p boards gallery                               # Each frame on a ready board, against its picture
ROUNDHOUSE_UPDATE_SCREENS=1 cargo test -p boards gallery   # Accepts how they look now
```

- **Each is cut from where it is on its board,** with the outermost where one frame holds another. Drawn alone, as `render --only` draws it, a component that fills what holds it would be as wide as it is by itself.
- **Its folder names the reach, input and width it's drawn for,** such as `handheld.touch.compact`, since its ID names only the values `each` drew it for. One outside a copy is in `desk.pointer.wide`, as the board is drawn.
- **The board is drawn without its windows and screens from a build,** each an empty box, since the gallery draws them only when it's asked. So a board is drawn the same in every checkout.
- **A picture that's no ready board's frame fails the test,** so one a board stops framing is deleted with it.
- **Like the apps' galleries, it runs only on a Mac,** in the full checks, and never in CI.
