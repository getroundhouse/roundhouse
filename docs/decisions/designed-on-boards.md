# The product is designed on boards the app's own engine draws

**Status:** Decided. What shows an option that isn't built is replaced by [boards-show-the-app.md](boards-show-the-app.md).
**First recorded:** 2026-12-09, in #3252.

How the product looks and what a person does with it are designed on boards, and settled there before code. A board is a Rust file in `design/boards`, written in `look`'s tokens and real components. The `boards` program draws it with GPUI, with no screen, from the checkout it's in. Code is built from what's ready, in the gallery and then in the app, as `docs/standards/design.md` says. It replaces [designed-in-brilliant.md](designed-in-brilliant.md).

- **A board shows what the app draws.** It's drawn by the app's engine with the app's values, so a decision made from its picture is made from what ships. Brilliant drew with a separate renderer, and its picture of how a part is now could be wrong.
- **A value has one source.** A board takes its colours, sizes and components from `look`, and it draws a foundation's values from what `look` holds as it's drawn. The gallery keeps no picture of them, since a change to the design is gated by the owner's approval and not by a picture's test. Brilliant kept every value and every component a second time, held to `look` by tests.
- **An agent can design wherever the repo builds on a Mac.** Brilliant's tools needed its Mac app open, so an agent on a remote hub couldn't design, and the owner couldn't see a design from another machine.
- **A board is reviewed, merged and tested as code.** A component's state that's gone doesn't compile, and a test refuses a screen the gallery doesn't have.
- **Boards written as code were level with Brilliant's.** One model judged 16 boards blind, in a comment on #2063.

## Chosen over

- **Staying in Brilliant,** as [designed-in-brilliant.md](designed-in-brilliant.md) had it. A design tool makes a bold option as cheap as a timid one, since nothing has to exist first. It lost on the three costs above: a second renderer, a second copy of every value, and tools that need one Mac app.
- **Options drawn only by the real app.** What's chosen is exactly what ships, but every option has to be built first. A board shows a built option where that's the true picture, and a draft made of components where it's quicker.
- **Carrying the Brilliant canvases over.** The four foundations were written again as boards. The component, pattern and screen canvases weren't, since what they drew is built and in the gallery. A component gets a board when it's next designed.

## What it costs

- **A draft reaches only `look`.** A part built in `transcript` or `client-ui` is a copy written by hand on a board, or the option is built in the app.
- **A board is a still picture,** so how a motion feels is judged in the app.
- **A board is drawn on a Mac.** On Linux it draws with no GPU and its text wraps differently, as #3255 measured.
- **Designing in code favours what's there.** An option made of the components that exist is the easiest one to draw, so a design that needs a new part takes more effort to show.
- **The Brilliant canvases are only in git's history,** two of them marked Ready for review and never settled: `Screens/Desktop/Chats/Plan to approve` and `Screens/Handheld/Chats/Dictation`.
