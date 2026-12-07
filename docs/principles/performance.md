# Performance

What fast means for Roundhouse, across every screen and client. How to measure the desktop app against these rules, the measurement bars and what helps meet them are in `docs/reference/performance.md`. What only a person can judge is in `docs/standards/manual-checks.md`.

- **A chat opens promptly, even with a long history.** Opening a session from empty paints real content without loading the whole log first.
- **Scrolling and typing stay smooth while agents work.** Streaming into the visible chat, running agents in other workspaces, and bursting output in a terminal do not drop frames or delay keystrokes.
- **Jumping does not drift.** Scrolling by anchor keeps the reader's place when items above change height or finish loading.
- **Large diffs and files stay interactive.** Opening and scrolling a large diff or file highlights what is on screen without blocking scrolling or typing.
- **An idle window draws nothing.** Moving status marks redraw only while work is running and visible, and carets stop blinking once idle.

The concrete timing targets are held in `docs/reference/performance.md` until automated timing tests enforce them.
