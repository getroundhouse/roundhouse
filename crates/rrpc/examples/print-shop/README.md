# Choosing an rRPC pattern

Start with the smallest promise the caller needs. The print shop uses the public rRPC API. The counter plays the client, the desk coordinates work like a hub, and the press does the work like a worker.

The tables suggest patterns for Roundhouse. Some of those calls use other protocols in the app. The example keeps [wire declarations](src/catalog.rs) and [connection setup](src/connection.rs) in one crate. Only the latter needs the runtime and transport.

Run the examples from the workspace root. Use a module name to narrow the run.

```sh
cargo test --locked -p print-shop
cargo test --locked -p print-shop --test consumer recovery::
```

## Commands

Start with [the service declarations](src/catalog.rs), [handlers](tests/consumer/shop.rs) and [callers](tests/consumer/rename.rs). A direct `.await` makes one attempt, which may still take effect after a timeout or disconnect. The desk can confirm an order entered its queue. Only the press can confirm it printed a page.

On a dedicated blocking thread, use `call.until(deadline).enqueue()?.wait()` as in [the provider check](../../../client-core/src/client/providers.rs). Keep `wait()` off the UI and executor threads.

The [cancellation and drain tests](tests/consumer/cancellation.rs) drop a query and a command reply over Iroh and stdio. See what frees the single call slot and what each side waits for during shutdown.

| Roundhouse use case | Example | What to copy |
|---|---|---|
| Confirm a write with no other result | [Label](tests/consumer/shop.rs) | Use `Command<()>` when success tells the caller enough. |
| Rename a project | [Catalog](tests/consumer/rename.rs) | Let the latest write win. A refusal such as `Rename::Empty` is a valid answer. After a timeout or disconnect, read the current name from the watch. Another client may have changed it since. |
| Create a chat with its first prompt | [Create an order](tests/consumer/orders.rs) | The desk claims the caller's ID and records the first page together. After a timeout or disconnect, a lookup can miss a write in progress. Reuse the ID if you choose to retry. |
| Append dependent prompts | [Append a page](tests/consumer/orders.rs) | Await the previous reply. Check its revision under the same lock or transaction as the edit. On `Changed`, read the queue again before deciding what to submit. |
| Save a file through the hub | [Replace a plate](tests/consumer/plates.rs) | Carry the original checkout ID and the remaining deadline to the worker. The worker checks identity as it writes. The hub waits for the answer. |
| Forward terminal input | [Print in order](tests/consumer/queue.rs) | Reserve submission order with `.enqueue()` when the next input can go ahead independently. Use `cx.forward` for a direct relay to the authorized press. Other printers can progress. |

**A revision can answer two questions.** If the queue is at 12, a view waiting through 11 is ready. An append expecting 11 is stale. Reuse a returned revision as a precondition only for the resource it describes.

[Project rename](../../../hub/src/server/projects/service.rs) also checks that a variable-size reply will fit before committing. It passes the caller's deadline to the local writer.

## Reads and subscriptions

| Roundhouse use case | Example | What to copy |
|---|---|---|
| Share state across windows | [Two readers](tests/consumer/rename.rs) | Use `State` and one view driver. Readers can skip intermediate values. A local wait timing out leaves the edit committed. |
| Show live writing while loading history | [Page preview](tests/consumer/proof.rs) | Use `Live` for the current page and a bounded `Query` for earlier pages. Place pages by number. A preview can skip updates, so get final text from the stored record. |
| Read a large result once | [Manuscript](tests/consumer/proof.rs) | Use `Snapshot` for a paged baseline. `Feed::deferred` lets the server [register the read before the scan finishes](../../../rrpc-runtime/src/deferred_tests.rs). |
| Gate calls on required state | [Stock](tests/consumer/setup.rs) | Register required and optional watches together. Apply the replacement baseline before resuming dependent calls. |

## Events and recovery

[The print log](tests/consumer/recovery.rs) is the worker-to-hub example. Use one retained stream per order, like one per chat. Put pages and completion on that stream when they must commit in order. Authorize only the designated consumer to open a processing watch. It can release events.

1. Keep `Publishers` on the press across connections to the same authorized desk. Publish even while disconnected.
2. Opening validates the starting cursor. Return success from `process_with` after the SQLite insert commits the event and its cursor. Await `next()` for progress or a write error, including for pages queued before opening.
3. On a fresh desk, load the last cursor for that order and open with `.after(saved)`. This also covers a disconnect between a commit and its acknowledgement. On `GenerationLost`, stop and report that the old run cannot resume. Starting a fresh run is an application decision.
4. Stop publishing before a planned shutdown and put a deadline around `flush()`. A retained topic must drain before you can retire it.

An existing watch follows [transport replacement](tests/consumer/events.rs). A fresh watch needs the application's saved progress. The press keeps its history in memory. Reopening the desk exercises recovery while that press survives.

| Can a gap be tolerated? | Can a position repeat within one watch? | Example |
|---|---|---|
| No | No, after success | [Printed pages](tests/consumer/recovery.rs) use `exactly_once`. |
| No | Yes | [Meter readings](tests/consumer/modes.rs) use `at_least_once`. Taking the maximum absorbs repeated totals. |
| Yes | No | [Chimes](tests/consumer/modes.rs) use `at_most_once`. A missed sound is fine. |
| Yes | Yes | [Diagnostics](tests/consumer/modes.rs) use `best_effort`. |

The sensors fill the publisher's buffer. A retained stream refuses the next reading. A lossy stream evicts the oldest reading. `Publishers` advances one position at a time. [The runtime test](../../../rrpc-runtime/src/replay_tests.rs) sends the same position twice to exercise all four modes.

## Jobs and files

- [Starting and joining](tests/consumer/jobs.rs) fits work such as building an image. A caller proposes a `Job<Print>` for one execution. The order is the exclusivity key. Follow the returned handle for both `Started` and `Existing`. A handle grants no authority. This printer uses `Recovery::MarkLost` because it cannot resume.
- [Cancellation and recovery](tests/consumer/ledger.rs) show how to save the ledger with private execution state. Resume under the original deadline. Confirm cancellation only after cleanup.
- [Transfers](tests/consumer/print.rs) and [local storage](tests/consumer/disk.rs) show how to return a reference, resume a download and upload pinned bytes. A transfer can resume because the receiver knows which bytes it stored.

## Transport tests

[The local adapter](tests/consumer/transport.rs) runs the generated client and server over in-memory pipes. For connection setup, see [Iroh and stdio](tests/consumer/duplex.rs). [Concurrent watches](tests/consumer/events.rs) exercise stream capacity under load. The barrier there belongs to the test. [Wire tests](tests/consumer/wire.rs) cover numbered fields and service names.

The [profile](src/connection.rs) names `print-shop/2`. rRPC supplies the suffix. Pin the full identifier `print-shop/2/rrpc/2` in a test so a change to either version prompts a review of which peers can still connect.
