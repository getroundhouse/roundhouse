# An area's components

How a piece that one area of the app draws, such as a call's line in the transcript or a workspace's row in the sidebar, is made a component, so a board can draw it as the area does. `docs/standards/components.md` says how `look`'s components are made, and an area's follow the same pattern.

**The test:** could a board make it from values written out in its Rust? If it can't, it needs something that belongs to the area, not to the component.

- **It's public, in the crate of the area that draws it,** such as `client-transcript` for a call's line, as the owner decided. The area draws it, and a board draws it as it draws any component, from the same calls. `look` stays free of the app's areas, as `components.md` says.
- **What it's given are plain values,** as the owner decided: words, numbers, `look`'s kinds and components, and the component's own options. What the area holds, such as a call in the session's log, is turned into those values by the area.
- **The area holds the state, and the component shows it.** Whether a line is open is something the component is given, and what a click does is a handler the area gives it. So a board draws it in each state it's given, and one given no handler draws as it would but does nothing. What only the area can give, such as what a find marked, is private to the area's crate. *Unconfirmed*
- **Its API is laid out as `look`'s components' is,** as "How a component's API is laid out" in `components.md` says. It's made by a function that takes what it can't be without. Its states are methods named for what they mean, what it holds goes in named slots, and what it does is a handler. *Unconfirmed*
- **Its design is on the board of the feature that owns it,** as the owner decided, such as a call's line on the board of a chat's calls. One that several features use is on one of their boards, and the others show it where they use it without designing it again. It has no sheet in the gallery and no row in `docs/spec/components.md`, and the gallery's screens draw it where the area does.
- **One that's used across areas belongs in `look`,** as the owner decided, since what every area shares is the design system's.
- **What isn't decided is in the crate's `on_boards`,** as `docs/decisions/boards-show-the-app.md` says, and moves out of it once it's chosen.

*Not built* for most of what `client-transcript` and `client-ui` draw, which is still built inside the area that shows it, and for the boards of their features, such as a chat's calls.
