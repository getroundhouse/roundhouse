# The transcript

**The hub assembles a chat and the app draws it.** The app holds only part of a chat, and which part changes as the person scrolls.

| Concept | Responsibility |
|---|---|
| Event | The hub [records what happened](what-the-hub-keeps.md), in order. |
| Transcript item | The hub [combines an event or part of one](../../crates/hub-transcript/src/reader/assembly.rs) with facts from related events. |
| Row | The client decides how to present one or more items, including what to show when a row is collapsed. |

**The transcript can change without rewriting history.** A tool call and its result arrive as separate events. When the result arrives, the hub [adds it to the call's item](../../crates/hub-transcript/src/reader/links.rs). The original call event stays as recorded.

## Before adding something to a row

**A row says the same thing however much of the chat is loaded.** Say where each fact comes from while designing the row. Give the code that draws it [just that row](../../crates/client-core/src/transcript_log/row.rs), the facts the hub supplies and what this device remembers, such as which rows are open.

**If a row needs a fact from another event, model the relationship in the hub.** Add the field to the protocol first. Never infer the relationship by scanning loaded items.

For example, the app might hold [only the 300th of 600 consecutive calls](../../crates/hub/src/store/events/tests/call_groups.rs) to the same tool. The hub supplies the group's count and boundaries and says which loaded call carries the heading.

## What the subscription carries

**Keep the view up to date even when no visible row changes.** The [transcript subscription](../../crates/protocol/src/client/window.rs) carries the requested window of items, call groups and the reply being written. It also tells the client which approvals are waiting and whether Retry is available.

An approval can be waiting outside the window. Starting a new turn can [clear Retry without adding an event](../../crates/hub/src/server/readers/tests/waiting.rs). The client can't infer either from the rows it has.

**Draw every row in a frame from [one immutable version of the chat log](../../crates/client-transcript/src/transcript/drawing.rs).** If the hub records a streamed reply [while the app draws](../../apps/desktop/tests/ui/streaming.rs), the reply must appear exactly once in that frame.

## What survives

- **Keep historical content available after files change, the worker disappears or the workspace is archived.** [Capture embedded images and videos](../../crates/worker/src/linked_images/keeping.rs) as attachments before recording the reply. If capture fails, keep the text and say what was skipped. A file link can still open today's file, and a pull request chip can show today's status.
- **Keep an item's [identity](../../crates/client-transcript/src/item_key.rs) when its position changes.** A queued prompt keeps its `client_msg_id` when recorded and when the agent takes it. A streamed block keeps its message ID and index when recorded.
- **Keep the reader's place as rows load or change height.** [Anchor scrolling](../decisions/transcript-has-its-own-list.md) to a row and an offset within it. The cost of drawing and scrolling should follow what's on screen, regardless of the chat's length.

## Find

**Never present a partial count as complete.** The app can count matches in loaded text. A [whole-chat count](../../crates/client-transcript/src/transcript/find/stretch.rs) comes from the hub unless the app has all the searchable text. Share the [rules for reading that text](../../crates/transcript/src/reading.rs) so the client highlights the matches the hub counted, in the same order.
