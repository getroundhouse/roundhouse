# Design

How the product is designed before it's built: where a design is set out, what has to be settled in it and in what order, how the owner decides, and how code is built from it and checked against it. `docs/standards/product-development.md` says how a new feature gets from an idea to an agreed design. `docs/reference/boards.md` says how a board is written and read.

**The test:** before code changes how something looks or what a person does with it, could you point to the part of the design that shows it, marked ready? If you couldn't, design it first, or ask.

## Design, then gallery, then app

A change to how the product looks, or to what a person sees and does, goes through three stages. Each starts once the one before is settled.

1. **Design.** It's set out on a board, and what it does is decided with how it looks, because neither can be judged without the other. What the board shows of it is built, but not wired into the app. The owner marks it ready.
2. **Gallery.** Move the chosen option out of `on_boards` into the component the board and app share. Cover each visually distinct state, including cases the board may omit, such as an empty list or a long title. Take new design questions back to the board. The owner approves the pictures.
3. **App.** It's wired to what the hub holds. Wiring adds nothing to how it looks. A gap it shows goes back to the design.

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
| Screens | What each client shows, made of those, with made-up data | `apps/` and `client-transcript` |

- **The foundations are designed to be right, not to record the app.** A foundation holds what everything else is made from. A value one place uses isn't a foundation because the app has it.
- **Design a pattern across all its uses.** Gather the scenes on one board first, each in its whole window or on the whole device.
- **Two agents don't change the same settled level at once.** Agents design different parts at the same time once what they share is settled, and the owner says who designs what.

## Where it lives

Each board is a Rust file under `design/boards/<area>/`. The `boards` program draws it from the current checkout.

- **For a component's states, call the same builder the app uses.** Pass plain values to show each state. If a board and the app build the same UI separately, extract a shared component as `docs/standards/area-components.md` describes.
- **For context, use `scene(…)`.** It shows how the parts fit together in the app. Use a mobile scene for a handheld design.
- **Build an option under discussion in `on_boards`** in the crate it would join. Use the board's layout and labels only to arrange and explain the design.
- **Draw foundations directly from `look`.** A board uses its tokens and defines no colours, sizes or components.
- **Show variations with `each`.** Compare components and foundation values at desk and handheld sizes side by side. With more than three lists of values, pick the cases worth showing.
- **Put the closest comparisons in columns.** Use rows for the second list and repeat the grid for the third. Label columns across the top and rows down the left. Align each copy at the top left. Omit combinations no client draws. A question's options are its columns. *Unconfirmed*
- **Content is made up,** as a fixture's is, since the repo is public.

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
- **The owner decides there or in the chat.** The decision is applied, the question taken off the board, and the options not chosen deleted. A principle or a note it gives is written on the board then, and the board's `Decided` log gets a line: its ID and name, the choice and why, the date and its PR.
- **A board made for one question isn't kept once it's answered and built.** The feature's board shows what was chosen. *Unconfirmed*
- **A foundation's board gives its principles and how its values are derived, then shows every value.** The values are drawn from `look`. Its only other pictures are under a principle the values can't show.
- **The issue tracks the work.** It names the questions, and its closing comment says what was decided, so that it's found from GitHub. So marking a board ready removes its `Decided` log.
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
2. **Pictures.** The app galleries compare scenes and component sheets with approved pictures. The board gallery does the same for components framed on ready boards, including foundation values. A gallery picture alone can't settle a design decision.

## Merging designs

- **Git merges boards, as it merges code.** Where one conflicts, the branch that comes second settles it and draws the board again.
- **A board that two branches changed is drawn and looked at** before it's committed.
- **`cargo test -p boards` checks scene names.** The compiler catches references to removed component states.
- **A conflict in what was designed is the owner's to settle,** as any open question is, and never whichever side came last.
