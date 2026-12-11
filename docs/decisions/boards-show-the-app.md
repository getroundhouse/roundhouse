# A board shows real pieces of the app

**Status:** Decided. *Not built* for what `transcript` and `client-ui` draw, and for a screen from a build.
**First recorded:** 2026-12-10, in #3599.

What a board shows of the app is drawn by the app's code. So a design is built as UI, not yet wired into the app, and an option that isn't decided is real code on `main`, in a module named `on_boards` in the crate it would join. The parts that lay out and explain a board, such as a heading, a box round something or a sentence, never stand in for a piece of the app. This replaces what [designed-on-boards.md](designed-on-boards.md) chose for an option that isn't built.

- **A lookalike can't show what a piece will look like.** A draft of a chip at 32 points copied the kit's padding, icon and text by hand, so its picture was only as right as the copy. The owner set the rule on 2026-12-10, on seeing such drafts in #3595.
- **The board keeps its design tools,** as the owner said, since how the board itself reads is designed too.
- **The design builds the UI,** as the owner decided on 2026-12-10. Open options live on `main`, as components or whole sections only boards show, and they're dropped once they're no longer relevant.
- **Code only boards show is beside the code it would join,** in that crate's `on_boards` module, as the owner chose on 2026-12-10. It can use the crate's private parts, and choosing an option moves its code out of `on_boards`.
- **Two policy tests hold it there.** Nothing but a board uses `on_boards`, and a board uses each piece of it. So taking a question off its board fails the tests until its options' code goes.

## Chosen over

- **Drafts made of the board's parts,** as designed-on-boards.md had it. A draft is quicker to change, and only as true as its copy of the kit.
- **An option kept as a patch beside its board,** drawn by applying it in a separate checkout, as #3601 first had it. A patch that changed nothing drawn gave the checkout's picture, pixel for pixel, and each build after the first took 7 to 22 seconds. But a patch goes stale as the code under it changes, can apply and still not compile, and needs machinery to apply and draw.
- **The change made by hand in the checkout,** as a screen from a build is drawn today. It keeps the change nowhere, so no other checkout can draw the picture again.
- **`on_boards` compiled only with a `boards` feature.** Cargo joins a workspace's features, so a workspace build turns it on for the app too, and the tests are needed anyway.
- **A crate for board-only UI.** It reaches only what other crates make public, so an option that changes a component needs a public way in that only boards use, or a copy.

## What it costs

- **An option that changes a built component needs a way into it,** such as the component taking its height from its caller, kept in that crate until the question is answered.
- **Board-only code is compiled with the app's crates,** and the `boards` program depends on each crate that has some.
- **A board can't reach `transcript` or `client-ui` yet,** so a call's line, a reply or the sidebar's rows aren't on a board.
- **A screen from a build is still a change made by hand,** and kept nowhere.
