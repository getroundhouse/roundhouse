# The transcript

**The hub assembles a chat and the app draws it.** The app holds only part of a chat, and which part changes as the person scrolls.

## What must stay true

Each rule names the code that keeps it. A change that has to get around that code needs a different design.

- **A row says the same thing however much of the chat is loaded.** Draw it from its own items, the hub's records and what this device remembers, such as which rows are open. *Kept by* [`row.rs`](../../crates/client-core/src/session_log/row.rs) in the session log, which gives code that draws a row that row alone.
- **The hub links what belongs together**, such as a call with its result or a remote command with its approval. An event says what it needs of what came before it, and what comes later is linked to it. *Kept by* [`hub-transcript`](../../crates/hub-transcript/src/links.rs).
- **Questions about the whole chat go to the hub**, such as which approvals are waiting or how many matches Find has. *Kept by* [`Delta`](../../crates/protocol/src/client/window.rs), which brings what's waiting along with the rows, and [`Transcripts`](../../crates/protocol/src/client/transcripts.rs).
- **Cost follows what's on screen, never the chat's length**, and loading or resizing a row never moves the reader's place. *Kept by* [the transcript's list](../../crates/client-transcript/src/list/transcript_list.rs).
- **An item keeps one identity** from pending to recorded. *Kept by* [`ItemKey`](../../crates/client-transcript/src/item_key.rs).

## The exception

Searching for a single letter covers only what's loaded. That changes what the search finds, never what a row says.

## Before adding something to a row

Say where it comes from while designing it. If the answer is another row, the hub has to send it. Add the field to the protocol first, even when the app could work it out.
