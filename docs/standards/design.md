# Design

How the product is designed before it's built: where a design is set out, what has to be settled in it and in what order, how the owner decides, and how code is built from it and checked against it. `docs/standards/product-development.md` says how a new feature gets from an idea to an agreed design. `docs/reference/boards.md` says how a board is written and read.

**The test:** before code changes how something looks or what a person does with it, could you point to the part of the design that shows it, marked ready? If you couldn't, design it first, or ask.

## Design, then gallery, then app

A change to how the product looks, or to what a person sees and does, goes through three stages. Each starts once the one before is settled.

1. **Design.** It's set out on a board, and what it does is decided with how it looks, because neither can be judged without the other. What the board shows of it is built, but not wired into the app. The owner marks it ready.
2. **Gallery.** What was chosen moves out of `on_boards` into its place in `look`, or in the screen's app, and is drawn in the gallery from made-up data. The gallery shows what the board didn't, such as a long title, an empty list, or each width. A question it raises about how something looks goes back to the design. The owner approves the gallery's pictures.
3. **App.** It's wired to what the hub holds. Wiring adds nothing to how it looks. A gap it shows goes back to the design.

**The gallery shows what's built, and a board what's being decided.** The gallery draws the app's screens and components from made-up data, each in every state that looks different. A test holds each drawing to its approved picture, so a change to how the app looks is seen in its PR. A board and the guide take their pictures of the app from it. A picture there shows what the code draws, and not that the owner decided it should.

**Nothing about how the product looks goes into what the app draws unless a ready part of the design shows it, however small the change.** Code that chooses for itself is how many small choices, each sensible alone, add up to a product that isn't one design.

**Each part's design is on one board.** A foundation and each of `look`'s components has a separate board, since everything shares them. Anything else is on the board of the feature it's part of, and a large feature, such as the chat, has a board that brings its features' boards together. A part built before it had a board gets one when it's next designed.

Three kinds of change need no design: one a person can't see, such as caching, one that puts back what the guide or the design already shows, and one the app settles, as "What the app settles" says.

**When the design lacks something, it's a decision, and isn't worked around.** A screen that needs a component nobody designed, a value the foundations don't have, or a state nobody thought of puts that on a board to decide, as "Deciding" says. Building what depends on it waits. This holds where `docs/standards/who-decides.md` would otherwise let an agent choose and mark it *Unconfirmed*.

## What's designed, in order

Each level is made only from the ones above it, and is settled before anything relies on it.

| Level | What it holds | In code |
|---|---|---|
| Foundations | Colour, type, space, shape and motion, by name | `look`'s foundations |
| Components | Buttons, fields, cards and the rest, each in every kind, size and state | `look`'s components |
| Patterns | How components are put together for one purpose that recurs, such as asking for a decision, or saying something went wrong, and when each form of it applies | Where they're drawn, and `look` where one part can hold it |
| Screens | What each client shows, made of those, with made-up data | `apps/` and `transcript` |

- **The foundations are designed to be right, not to record the app.** A foundation holds what everything else is made from. A value one place uses isn't a foundation because the app has it.
- **A pattern is designed from every use of it at once.** The uses are gathered on one board first, each in its whole window as the gallery draws it, so that they're redesigned as one set.
- **Two agents don't change the same settled level at once.** Agents design different parts at the same time once what they share is settled, and the owner says who designs what.

## Where it lives

A design is set out on boards. A board is a Rust file in `design/boards`, in a folder for its area, such as `design/boards/foundations/colours.rs`. The `boards` program draws it with the engine the app is drawn with, from the checkout it's in. So a board shows what that branch's code draws, and it's branched, reviewed and merged with the rest of the repo.

- **A board is written in `look`'s tokens and components.** A board can't define a colour, a size or a component, so it can't show something the app couldn't draw.
- **How a part is now is never drawn by hand.** It's the gallery's approved picture of a screen, or a real component in a real state.
- **A foundation's values come from one place, `look`.** The board draws them from what `look` holds as it's drawn, at a desk's sizes and at a handheld's. So a retuned value changes the board, and nothing on it is retyped or kept as a picture. No approved picture holds a foundation's values, as the owner decided: a change to the design needs his approval, and that's the gate.
- **What a board shows of the app is drawn by the app's code,** as the owner decided: a component, a gallery screen, or what's being designed, built in the `on_boards` module of the crate it would join. What lays out and explains the board never stands in for the app. *Not built* for what `transcript` and `client-ui` draw, and a screen from a build.
- **A design for a handheld is shown with the iPhone gallery's screens,** and a component or a value at a handheld's sizes is drawn on the board with `each`, beside it at a desk's.
- **What a part varies by is drawn from one line, with `each`,** as the owner decided. One list is columns, the part once for each value, as the Type board shows its kinds. Two are columns and rows, and a third draws the grid again for each of its values. With four, the board's author picks the cases worth showing. A list is a dimension's values, combinations, a question's options or a component's states.
- **What's compared most closely is the columns, and what's compared least a third list,** so the closest comparisons sit side by side. The columns are named along the top and the rows down the left, and each copy is at its cell's top left. Combinations leave out a pairing no device has, such as a desk with touch. A question's options are its columns. *Unconfirmed*
- **Content is made up,** as a fixture's is, since the repo is public.
- **A board's picture isn't committed.** It's drawn from the file whenever it's looked at.

## Deciding

A board has a status, which its file sets and its picture shows at the top.

| Status | Meaning |
|---|---|
| Exploring | Being worked on, and not to be built |
| Ready for review | The agent thinks it's settled, and the owner hasn't said so |
| Ready | The owner settled it, and it can be built |

Only the owner marks a board ready, or agrees to changing one that is.

- **An open question is on the board, with its options side by side at their true size.** It has an ID, two to four options, what each costs, and the one the agent recommends with its reasons. The board's rail lists the open questions under `To decide`. A question for later is on the issue.
- **Where a part is only judged with what's around it, an option is shown in its whole window.** A crop is enough where the choice is simple and the part is plain without its surroundings.
- **The owner decides there or in the chat.** The decision is applied, the question taken off the board, and the options not chosen deleted. It leaves a line in the board's `Decided` log: its ID and name, the choice and why, the date and its PR.
- **A board made for one question isn't kept once it's answered and built.** The feature's board shows what was chosen. *Unconfirmed*
- **A foundation's board gives its principles and how its values are derived, then shows every value and the foundation in use.** The values are drawn from `look`. In use is one window, one iPhone screen and the few parts a principle points at.
- **The issue tracks the work.** It names the questions, and its closing comment says what was decided, so that it's found from GitHub.
- **When the design contradicts itself, the guide or the code, don't pick a side.** Put it on the board.
- **Pre-build product behaviour is settled in the issue or proposal beside the design,** and once built, user-facing changes update `docs/guide/` while tests hold the detail.

## Building from it

Read the part's board, and what's open on it, before writing code. Examples elsewhere only illustrate, and can be behind.

- **Keep the design out of the code.** No comment names a board, a decision's ID, or how the code differs from a design. A difference is settled in the design.
- **A design merges before the code that's built from it,** in a separate PR, unless the owner asks for one.

## What the app settles

A board can't show everything. These are settled in the app, and where one changes what was designed, the board is changed to match:

- how something feels: whatever follows the pointer or a finger, scrolls, streams, or can be interrupted
- what real content does, such as a long reply, or a thousand files
- the keyboard, focus and what an assistive app says
- how text is drawn at each pixel density

Motion is shared between them. What moves, in what order, for how long and on what curve is designed, in `look::motion`'s names, and those are what the code uses. A board is a still picture, so how a motion feels is judged in the app. *Unconfirmed*

## Checking one against the other

1. **Values.** A board draws with `look`'s tokens, so its values are the code's. Tests hold the tables in `docs/spec/` to `look`'s values, at each reach. A value only one component has belongs to that component in `look`, and becomes a foundation once a second component uses it.
2. **Pictures.** A screen on a board is the gallery's approved picture, pixel for pixel, and an option is drawn by the code that would be built.

## Merging designs

- **Git merges boards, as it merges code.** Where one conflicts, the branch that comes second settles it and draws the board again.
- **A board that two branches changed is drawn and looked at** before it's committed.
- **`cargo test -p boards` refuses a board that names a screen the gallery doesn't have,** and a board that names a component's state that's gone doesn't compile. So two branches that can't both stand don't merge quietly.
- **A conflict in what was designed is the owner's to settle,** as any open question is, and never whichever side came last.
