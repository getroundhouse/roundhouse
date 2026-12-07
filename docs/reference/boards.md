# Boards

How to write a design board and read its picture. A board is a Rust file in `design/boards/<area>/<name>.rs`, written in `look`'s tokens and real components, and the `boards` program draws it as that checkout's code draws it. `design/boards/components/chip-kinds.rs` is the example. `tools/board` is the library, and its `outline` module has each function's doc.

## A board's file

```rust
use board::prelude::*;

pub fn chip_kinds() -> Board {
    board("Chips, as the gallery draws them").status(Status::Ready).of([
        says("Every kind of chip, each in every state it has, as the app draws it."),
        section("The sheet").of([frame("file", look::chip(ChipKind::File, ChipSize::Regular, "model.rs"))]),
    ])
}
```

- **The file's folder is its area of the spec,** such as `chats`, and its function is named as the file is, with `_` for each `-`. The build finds it, so a board is listed nowhere.
- **Every part is a function named for what it is,** and what a part holds is the array in `.of([…])`. So the file's indentation is the board's tree.
- **`use board::prelude::*;` brings in everything a board names:** the parts, `look` for its components, and the tokens.
- **A file opens with a `//` comment, not `//!`,** since the build takes it in with `include!`.

## The parts

| Part | What it is |
|---|---|
| `board("Title")` | The board. `.status(Status::…)` is `Exploring` unless it says. It holds a `says` first, then the parts below |
| `says("…")` | One sentence of what the board, a section, a part or a question is for, first in what holds it |
| `section("Title")` | A part of the board under a heading and a rule |
| `part("Title")` | A part of a section, under a smaller heading |
| `question("Q1", "Title")` | An open question, drawn as a small board. It holds a `says`, what the options are judged against, two to four options and one `recommend` |
| `option("id", "Title")` | One of a question's options. It holds what shows it and one `cost("…")`, which says what choosing it costs |
| `recommend("id", "…")` | The option a question recommends, by its ID, and why |
| `decided("when", "…")` | An entry of the rail's Decided log. `.name("…")` says what was decided |
| `note("id", "…")` | A note pinned to the element with that ID, with a line to it. Written straight in the board, it's drawn beside what holds that element. Anywhere else, it's drawn where it's written |
| `rail()` | Where To decide and Decided go. A board without one has the rail at its top right |
| `stack()`, `across()`, `grid(n)`, `panel()` | Written straight in the board, a column, a row or a grid of sections and questions |

The rail is drawn from the board's questions and decisions, so it can't disagree with them. A question that's decided is taken off the board and leaves a `decided`.

## What a part shows

**How a part is now is never drawn.** It's one of two things:

- **`screen("request-failed")` is the gallery's approved picture of that screen,** from `docs/spec/screens`, at its true size. `screen("phone/chat")` is the iPhone's. A caption under it says it's the gallery's.
- **`.cut(x, y, width, height)` shows only that box of a screen,** in points from its top left. Cut to what's being decided, since a whole window set down three times pushes the first question far down the board.
- **`frame("id", look::button(…))` is a real component in a real state,** drawn by `look`'s builder. `holder("id", look::list_row(…)).of([…])` is one that holds parts.

**What isn't built is a draft,** made of these, every value a token:

| Draft | What it is |
|---|---|
| `stack()`, `across()`, `grid(n)` | A column, a row, and rows of `n` columns |
| `panel()` | A surface, such as a card's, laid out as a stack |
| `text("…")` | Words set as `.typeset(Type::…)`, `.ink(Color::…)` and `.emphasis(true)` say |
| `words("…")` | Words set as what they're in sets them |
| `icon(Lucide::…)` | Any of Lucide's icons. `.size(IconSize::…)` and `.ink(…)` |
| `shape(Shape::…, Color::…)` | A `Rule`, a `Circle` or a `Square` |
| `mark(Signal::…)` | A workspace's or a chat's mark, held still. `.work(Work::…)` and `.size(Size::…)` |

A box takes `.gap`, `.pad`, `.pad_x`, `.pad_y`, `.align`, `.justify`, `.fill`, `.strength`, `.edge`, `.sides` and `.corner`. A box, a text and a part with a heading take `.width` and `.height`, as a `Length` or a whole number of points, and a sentence or a note wraps at its `.width`. `.at(x, y)` places a part out of the flow, and `.options(Arrange::…)` sets a question's options out.

**What a part shows takes an ID,** so a note is pinned to it and the commands below find it. A question, an option, a `frame` and a `holder` take it as their first argument. A section, a part, a screen, a draft and a note take it with `.id("…")`. A sentence, a decision and the rail take none. `reuse("euston", row(…))` puts `euston.` before each ID a helper makes, so a helper is called twice.

## The rules its Rust keeps

`cargo run -p boards -- check AREA/NAME` refuses a board that breaks one, each as `file:line:column`, and so do the tests of `boards`, on any machine.

- **A file holds `use` lines, the board's function and helpers.** A helper takes parameters and returns a `Part`, and none calls itself.
- **A function's body is one expression** of calls, method calls, arrays, paths and literals. So there's no `let`, closure, `if`, `match`, loop or macro.
- **A size or a colour is a token,** such as `Space::Small` or `Color::text_muted()`. A width, a height, a place, a cut and a grid's columns are the only numbers.
- **A part goes only where it's held,** and takes only its methods. Each ID is on one element, and a note's ID is some element's.
- **A question has two to four options, each with a cost, and one recommendation.**
- **A screen is one the gallery has.** A component's state that's gone doesn't compile.
- **The file is formatted as `rustfmt --config-path design/boards/format.toml FILE` formats it,** run from the repository's root. A sentence stays on one line however long it is, and a call, a chain and an array still break at 120 columns. Plain `rustfmt` takes minutes on a board, since it never breaks a string and the repo's settings hold a line to 120 columns.

A board's file isn't held to the 400 lines other Rust files are.

## Reading a board

A board's picture is often thousands of points tall, and a picture over 2,000 pixels on a side is shrunk before an agent sees it. So read a board a part at a time, each part by its ID, never by cropping a picture. All but `check` need a Mac, and a checkout that has fetched the screens' images with `git lfs pull`.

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
- **`render --only ID` draws one element alone,** laid out by itself at its own size, as the chips board's sheet is compared with the gallery's.

A picture's true size is two pixels to a point, as the gallery's pictures are, so a screen on a board is its approved image pixel for pixel.
