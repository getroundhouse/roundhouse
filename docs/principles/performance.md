# Performance

**Keep scrolling and typing smooth on every screen, on desktop and phone.** That includes when replies stream, terminals fill with output and agents work in other workspaces.

- **Show useful content promptly.** Open a chat with the [items the reader needs](../../crates/protocol/src/client/window.rs) without waiting for the whole history. [Keep the reader's place](transcript.md#what-survives) as rows load or change height.
- **Defer or skip optional work before it delays interaction.** Keep large diffs and files readable and interactive even if [highlighting](../../crates/look/src/highlight/spans.rs) takes too long.
- **Keep the cost of each frame proportional to what's visible or changed.** Opening a subagent with hundreds of calls shouldn't make every frame draw them all. Where possible, [test how much work a frame does](../../apps/desktop/tests/ui/scrolling/cost.rs) by counting rows drawn.
- **Coalesce unseen updates when the latest state is enough.** Send a slow client the [newest terminal picture](../../crates/hub/src/server/terminals/tests/watching.rs) once it's ready. Preserve keystrokes, ordered changes needed to reconstruct state and [events the receiver must process](protocol.md#subscriptions).
- **Let an idle window stop drawing.** Animate status marks only while the work is running and the mark is visible. Stop blinking idle carets. Request another frame when something visible changes.

See [desktop timing targets and measurements](../reference/performance.md) and [what to check by hand](../standards/manual-checks.md).
