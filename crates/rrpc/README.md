# Typed calls and subscriptions

## Quick start

Keep a generated client for as long as the same device can act on the same hub. A caller can run a query, submit a command and open a watch through that client. The host handles authentication and reconnects for all callers.

Run the [print shop walk-through](examples/print-shop/README.md#quick-start). It starts both peers on local pipes, edits a title and restarts the shop. The same client and watch see the new catalog.

```sh
cargo test --locked -p print-shop --test consumer quick_start::
```

| Who writes the code | What it uses |
|---|---|
| Service author | Declare messages, methods and directions with `rrpc`. Implement the generated trait on the server. |
| Caller | Take a generated client. Await a query or command, or use `.snapshot()` or `.watch()` on a subscription. |
| Host | Keep one `rrpc_runtime::Session` per authorization. Supply each authenticated connection and report its loss. |
| UI adapter | Draw the current value from the watch. Use the command reply for the next action or to show a refusal. |

The host gives callers a generated client such as `CatalogClient::new(session.client())`. Inside rRPC, `Link` connects that client to the runtime. Tests can supply a stand-in link. Application calls need only the generated client.

## Service declarations

Declare wire values with `#[rrpc::message]`. A field or variant keeps its number when renamed. Give each nested value its own declaration. `#[rrpc::message(transparent)]` encodes a single field directly.

Use `#[rrpc::message(open)]` on a data enum when readers can safely handle new variants. A new number then reads as `Self::Unknown`, even inside a list. An optional restriction stays `Some(Unknown)` so a caller can distinguish it from no restriction. Use `#[rrpc::message(open = Self::Id(Id::Unknown))]` when a nested value already represents the unknown case. Each variant still requires a numbered map, and known variants must carry their required fields.

[The print shop](examples/print-shop/src/catalog.rs) declares two services and combines them into a direction. The generated client, handler trait, dispatcher and method list share one declaration. Build the wire package with `rrpc` alone. Add `rrpc-runtime` and a transport where connections run.

## Connections

The host authenticates and authorizes the peer. A profile names the wire contract, and each direction lists the services the caller can use. The wire crate needs only `rrpc`.

```rust
use std::time::Duration;
use rrpc::{Profile, Side, Wire};

struct Shop;
impl Profile for Shop {
    const WIRE: Wire = Wire::new("shop/2", 8 << 20).zstd();
}

#[rrpc::service]
trait Prices {
    #[rpc(timeout = Duration::from_secs(3))]
    fn price(id: u64) -> Query<u64>;
}

#[rrpc::protocol(profile = Shop, caller = Side::Initiator)]
trait ToShop: Prices {}
```

Use `Side::Responder` for calls back to the initiator. Omit `caller` for a symmetric direction. Put application guarantees on the profile type as ordinary constants or traits.

**Negotiate one identifier.** The profile supplies `shop/2`. The library appends its [wire version](../rrpc-core/src/profile.rs), so `rrpc::protocol_id::<Shop>()` returns `shop/2/rrpc/2`. Use its bytes for ALPN. The complete identifier can occupy up to 255 bytes.

Change the application version for an incompatible change to the service contract. Change the rRPC wire version when a peer using the previous framing, encoding or exchange rules would misread the new protocol. A library release alone leaves the identifier unchanged. Pin the complete identifier in an application test so a wire change prompts a review of which peers can still connect.

**Start once per transport.** Give `rrpc_runtime::Connection::<Shop>::builder(transport)` a negotiated transport. Attach the authorized router with `.serve(ToShop::server(handler))`, or omit it for an outgoing-only connection. Call `.start()?` on the runtime or `.start_on(handle)?` from another thread. The runtime checks the profile and side before dispatch. Keep the connection alive. Either peer can serve and call at the same time.

- Iroh supplies the authenticated key and selected ALPN. Pass `rrpc_iroh::Iroh::new(raw)` for a dedicated connection. If the host accepted a stream to check access on first use, pass it unread through `.with_accepted(stream)`. Every stream starts with the first frame length.
- For a trusted pair of pipes, use `rrpc_stdio::negotiate_profile::<Shop>` with complementary sides and a peer identity supplied by the host. Each peer sends its side, a one-byte length and the same complete identifier. Both sides check the preface before dispatch.

**Answer before everything is ready.** A host that takes a while to start can serve one service straight away and the others later, on the same connection. Register the first on a `Router`, then call `.rest_later()`. It returns the router to serve and a `Rest`. Until the host calls `rest.serve(router)`, calls to the other services get `Unavailable` and their handlers never run. The rest can be served once, and nothing can be removed or replaced. Tell the caller through the first service when the others are there, since rRPC doesn't.

**Lifetime.** A `Connection` owns one transport. Calling `connection.close(reason)` or dropping the owner closes the transport. `connection.closed().await` returns the local reason once incoming exchanges have ended. Started commands can still be running. The [session](#keeping-clients-through-a-redial) determines how long a caller can keep using its client.

**Compression.** A profile with `.zstd()` requires both peers to read plain and Zstandard frames. Sending defaults to plain. Each side can choose `.with_compression(Compression::Zstd)` independently. Keep secrets separate from peer-controlled data. The [print shop tests](examples/print-shop/tests/consumer/duplex.rs) exercise the same profile over both adapters.

Roundhouse uses compression on paired Client 7 connections, including direct LAN paths. Loopback sends plain frames.

The four-byte big-endian header holds a four-bit encoding tag followed by the byte length of the body. Plain frames use tag 0. Tag 8 marks a single independent Zstandard frame. The Zstandard header must give the decoded size. Both sizes must fit the frame limit. Snapshot pagination uses the original bytes. Profiles limit frames to less than 256 MiB. Compression and decompression share a process-wide limit of one blocking job per available CPU, including work that outlives a cancelled wait.

## Keeping clients through a redial

The host creates `Session::new(ToShop::spec())` and hands out `PricesClient::new(session.client())`.

After checking the peer, call `session.authenticated(connection.channel())?`. Queries, commands and watches can start immediately. When an action depends on a particular snapshot, wait for that snapshot in the application. Other calls can proceed while it loads.

Call `session.disconnected()` on loss. A command submitted offline fails immediately. Each admitted command stays on the original connection and counts in its drain. Watch registrations share that connection's call capacity, and each watch holds a watch slot.

Keep the session through temporary outages. End it on revocation or a change of hub or device and invalidate the shared views. Old clients cannot act on the next pairing. When an authorization lasts only for one worker process, end its session with that process.

**Automatic reconnects.** Call [`reconnect::run`](../rrpc-runtime/src/reconnect.rs) on the connection thread. Supply the startup timeout, retry delays and three functions that connect and authenticate the peer, wait for an event or deadline, and publish state changes. Return `Event::Ready` directly from a successful dial. The runtime resets the backoff.

A host that tracks initial data separately can return `Event::CatchingUp` to start the timeout. Report `Event::Ready` when the data arrives. Calls on the authenticated session can proceed throughout.

## Unary calls

See [unconditional renames](examples/print-shop/tests/consumer/rename.rs) and [conditional queue edits](examples/print-shop/tests/consumer/orders.rs) for two uses of a revision.

A generated RPC returns an inert `Query<T>` or `Command<T>`. Await it for `Result<T>`. Use `AtRevision<T>` wherever an input or outcome requires a revision. A generic function taking a future can use `.into_future()`.

The session admits a new command on its current connection. A menu can stay open during a reconnect. If an edit depends on a particular version of a record, send the expected revision with the edit. The handler can then reject an outdated edit even when the connection never changed.

Call `.enqueue()?` to reserve capacity, order, connection and deadline synchronously. Otherwise the first poll admits the call. Spawning independent tasks gives no submission order. An admission error sends nothing and leaves earlier submissions intact.

| Call | Admitted handle | Dropping the handle |
|---|---|---|
| `Query<T>` | `PendingQuery<T>` | Cancels an independent query and frees local capacity immediately. See [ordered calls](#ordered-calls) for shared streams. |
| `Command<T>` | `CommandReply<T>` | Stops observing the reply. The connection continues the attempt. |

Await an admitted handle or call `.wait()` on a dedicated blocking thread.

For a view that replaces a pending read, keep an `Option<QueryTask<D>>`. Call `query.replace(&mut task, start)` with a function that starts delivery of the outcome or rRPC error and returns its cancel-on-drop handle. This releases the previous independent call slot before admission, even when another thread handles decoding.

Cancelling an independent query closes its stream once any active poll returns. On stdio, a pending chunk can delay closure until credit arrives or `io_timeout` expires. When the server sees closure it drops the async handler. Blocking work already running must check cancellation itself.

**rRPC makes one attempt per command.** After a timeout or disconnect, the command may still take effect. The application decides whether another attempt is useful and safe. For a rename, let the watch show the current name. Repeating the edit could overwrite a newer name.

The method timeout bounds how long the original caller waits from submission. Shorten it with `.until(deadline)`. Local queueing and forwarding consume that budget. Each sender passes the remaining duration to the next peer. Carry `cx.deadline()` into nested calls and keep the same deadline across retries in one wait.

Each receiver measures the remaining duration from the request's arrival. Transit time still counts against the caller's wait, so a remote handler can start after the caller times out.

**Only an explicit cancel stops a command that has started.** A timeout or disconnect ends the wait for its reply. The handler runs to completion and keeps its call slot, so limit each wait on another process or service. A command still waiting for its turn never starts. Cancelling is a separate request that names the work, as in [jobs](#jobs-and-transfers).

## Draining commands

**Each direction has its own cutoff.** Calling either API sets the cutoff immediately, before polling the returned future. Dropping a wait leaves the work running. Completion says nothing about success.

**Outgoing commands.** `Connection::drain_commands()` captures outstanding commands on that connection. Queries and watches never count. A reply, failure, timeout or disconnect ends each attempt. Later commands can run and count toward another, overlapping wait. Use `drain_commands_except(&["Connection.set_activity"])` to skip qualified method names for one wait. See the [Iroh and stdio tests](examples/print-shop/tests/consumer/cancellation.rs).

**Incoming commands.** Create one `rrpc_runtime::ServerDrain::default()` for the host. Attach it with `builder.with_server_drain(drain.clone())` on each connection, including replacements, or with `Server::with_server_drain` when serving streams directly.

Call `drain.begin_shutdown()` in the host's shutdown task. Bound the wait with one timeout across all peers before closing the transports. A handler that signals shutdown returns `cx.reply(...)` as usual. Waiting there would include its own reply.

Shutdown permanently refuses new requests with `Overloaded`. Repeated waits cover the same exchanges. A standalone query, watch or partial request never counts. A started command counts until its handler ends, even if its caller has left.

- An independent command releases its call slot after replying. A flush can leave bytes buffered. The caller closes its writer after reading the reply or giving up. The server waits for that closure under the stream limit and I/O timeout.
- An [ordered burst](#ordered-calls) counts from its first admitted command until the burst ends. A query on that stream can delay shutdown. Later requests receive numbered refusals so earlier calls can still get their replies.

## Ordered calls

Declare `ordering = Printer(id)` to serialize by that domain and key on a connection. [The print queue](examples/print-shop/tests/consumer/queue.rs) sends a burst through a relay over Iroh and stdio. Only submit ahead if the next action makes sense independently of the previous result.

A unary handler returns `HandlerResult<T>`. Use `cx.reply(value)`. A local handler holds its turn until it ends, even if its caller times out. The turn belongs to one connection, so after a replacement the old handler can overlap a new call on the same key.

A direct relay may return `cx.forward(destination.print(id, page))` after authorizing the destination. Only the returned instruction takes effect. The dispatcher checks the same ordering key and call kind, caps the deadline and admits the downstream call before releasing the turn. The original caller gets the downstream reply. Use this only for ordered calls. If a local commit depends on the answer, await it inside the handler.

When authorization lasts for one connection, end its session when the connection closes. The dispatcher admits a forwarded call after the handler returns. The client must still address the peer the handler authorized.

Both peers must agree to ordered calls. Each active key uses one duplex stream. The receiver checks consecutive request numbers and dispatches in stream order. Replies carry those numbers and may return out of order. A blocked reply write can delay other replies on that key. Each key can use up to `calls - 1` slots to leave room for another. With one slot only one call can run. Already-sent ordered calls keep consuming replies and holding slots when their handle is dropped. Unsent queued ordered queries with a closed reply receiver are skipped without taking a ticket.

The first request the server understands establishes the ordering key. An unknown method, a service the router doesn't serve or unreadable arguments get a numbered `Unsupported` without running a handler. A service [left for later](#connections) gets a numbered `Unavailable`. Later requests can still use that method with different arguments. A gap in the numbers or a conflicting key ends the burst.

When the server lacks capacity for a numbered request, it returns `Overloaded` for that request without running its handler. Earlier calls keep their replies and the key remains usable. An initial unnumbered `Overloaded` refuses the whole burst before dispatch. If the connection drops before that refusal arrives, the client cannot tell whether the work ran. An unnumbered failure after a numbered reply is a protocol error.

If a reply exceeds the frame limit before writing starts, the server sends `TooLarge` with the same number when the smaller failure fits the remaining budget and frame limit. The handler may already have taken effect. A partial write stops the sequence.

An expired request still waiting to be written takes no number. A gap, lost stream or timeout after sending stops the sequence. Several effects may already have happened. Replace the connection and reconcile before admitting dependent work. Nothing moves pending input to the replacement. Once every answer has arrived, the next burst can use a new stream.

The session remembers each stopped key until replacement and refuses new calls on it with `Disconnected`. Active and stopped keys together can occupy at most `Limits::calls` entries. If all entries are occupied, another key gets `Overloaded` even when call slots are free. Replacing the connection clears these entries. The host must still reconcile uncertain effects.

A reply with a valid frame and matching number completes its turn even if the caller cannot decode the value. That caller receives `Error::Malformed`. A broken frame or unknown number leaves the order uncertain and stops the key. Neither error triggers a retry.

## Subscriptions

Use [`State` for a current value or `Live` for a preview](examples/print-shop/README.md#reads-and-subscriptions). Both can recover from a fresh snapshot. To process individual events, use [`Events` and choose a delivery policy](examples/print-shop/README.md#events-and-recovery).

Use `#[subscription] fn inventory() -> Snapshot<Stock>;` for a paged state read that ends after one value. The handler returns `Feed<Stock, ()>`. The caller uses `.snapshot()`. For a typed refusal before registration, declare `Admission<Snapshot<Stock>, Reason>`.

Both deadlines start at submission. The open timeout covers registration or refusal. The read timeout includes registration, the baseline and every page. A method can override the read timeout with `#[subscription(read_timeout = SCAN_LIMIT)]`.

Use `Feed::new(value, through)` when the encoded baseline is ready by `cx.open_deadline()`. This cutoff includes time spent receiving and dispatching the request. For a slower scan, check access and install the receiver first, then return `Feed::deferred(scan()).follow(next)`. The future has until `cx.deadline()` to yield `rrpc::Result<(S, u64)>` with the snapshot and its position.

Pass a source to `feed.follow(source)`. The feed owns it. Implement `rrpc::FeedSource<U>` with `async fn next(&mut self) -> rrpc::Result<rrpc::Change<U>>` to read a receiver or advance a cursor. The server finishes writing each update before asking for the next one. [The preview](examples/print-shop/tests/consumer/proof.rs) keeps its receiver in the source. A closure that returns a future still works when the future owns everything it needs.

When the scan itself positions the receiver, return `Feed::deferred_with(scan())`. The scan yields `(snapshot, through, source)`. The first update can then pick up where the snapshot left off.

Use either deferred form only when both peers understand `Registered`. The runtime sends it before polling the future. Both `snapshot()` and `watch()` wait for the complete baseline. A failed scan returns its error. The server drops the pending future when it sees the stream close or the read deadline expires.

Use `rrpc_runtime::register` to start required and optional subscriptions together. The optional result has its own wait. The host owns the handshake, groups readers by role and installs each receiver before publishing data. [The stock example](examples/print-shop/tests/consumer/setup.rs) exposes dependent calls only after required admission. The host serializes replacement with admission, checks `Watch::ready()` and applies the replacement baseline before resuming those calls. A readiness check alone cannot reserve a connection for dispatch.

## Shared views

For a state or live subscription, implement `rrpc::Apply<Change>` on its snapshot beside the declaration. Consumers that need a shared copy can add `rrpc-views` and import `ViewExt`. The [catalog](examples/print-shop/src/catalog.rs) keeps the current title. [Two readers](examples/print-shop/tests/consumer/rename.rs) share each complete value.

`let (view, driver) = catalog.title().view().await?;` opens the watch. For a service that can refuse, match `Admission` to obtain the pair. The host schedules the driver once on its executor and keeps it running. Dropping the last view stops the driver.

Clone the view for independent observers. Read `current()` after subscribing and after each `changed()` notification. Slow observers skip intermediate values. Each publication shares one immutable value, its applied revision and its freshness.

Each batch or progress update normally clones the snapshot once because the previous publication stays readable during application. Changes to a clone must leave published values intact. For large snapshots, share immutable parts so that copying the snapshot stays cheap.

Use `.at_least(revision)` before opening or `wait_through(revision, deadline)` on a consumer thread. A local timeout leaves a committed write intact. During watch recovery, the last value remains visible but stale until a complete replacement passes `validate`. A failed change ends the driver. Reopen to recover.

A host can create `View::new()` before connecting. Schedule the future returned by `view.connect(read.view())` once for the session. Its watch follows redials. Call `invalidate(error)` before changing authenticated peers, callers or access scopes.

**Sharing across screens.** When screens open the same read independently, the host can keep `let subscriptions = rrpc_views::Subscriptions::new(session.client());` and hand out `let catalog: CatalogClient = subscriptions.client();`. Call `subscriptions.start(schedule)` after authentication and `subscriptions.disconnected()` on loss. Each screen can then take `rrpc_views::Shared::new(catalog.title())` and observe its `view()`. Identical reads share one driver until the last handle drops. [Roundhouse’s host](../client-core/src/client/lists.rs) also clears the published values before switching to a different pairing.

## Recovery

A snapshot consumes one baseline. A watch registers once, returns the initial value and follows changes. Advance local visibility only after applying an update.

An authenticated redial starts a new history for state and live watches. The last complete value can remain visible as stale. rRPC discards partial pages and buffered changes from the old connection. It supplies a complete replacement even when its revision is lower. An explicit `.at_least(revision)` still applies. A gap on the same connection keeps the learned lower bound. Processing watches resume at the saved cursor and reject a different source.

An explicit open returns the typed `Admission` when a service can refuse. A refusal during automatic recovery ends that watch with `Error::Unavailable`. The last delivered position stays unchanged and the reader stays unready. Open explicitly to obtain the current reason.

A state or live feed installs its receiver before capturing the baseline. Return `Error::Lagged` on overflow. The runtime discards partial pages and requests a fresh baseline. Silence is valid after recovery. Each partial frame has a deadline.

## Processing events

[The print log](examples/print-shop/tests/consumer/recovery.rs) saves a cursor with each entry and resumes after a failed write or a disconnect. [The sensors](examples/print-shop/tests/consumer/modes.rs) show which events to keep when a stream fills up.

Create one `rrpc_runtime::Publishers::new(bytes_per_stream, limits)` for an authorized peer. Keep it across connections and pass a clone into each router. The [Iroh example](examples/print-shop/tests/consumer/events.rs) opens one watch per chat.

- Publish with `rpc.publish(RunsService::events(chat), event)?` even before connecting. Each method and encoded argument tuple has independent in-memory history. Use stable encodings for stream keys. The position is a `u64` or a type that converts to and from `u64` without loss.
- Authorize the caller and chat in the service handler before returning `rpc.open(RunsService::events(chat), &cx)`. Only the consumer responsible for committing effects may open a processing watch. A raw snapshot or watch never releases events.
- Open with `api.events(chat).process_with(record).watch().await?`. The watch opens once the starting cursor is valid. The same loop processes queued and live events in order. The read deadline covers opening, including on reconnect. It leaves handler time to the application.
- Keep the watch alive and await `next()` for cumulative progress or failure. Notifications can coalesce. If a caller depends on a specific write, wait until the observed cursor reaches that position. A ready watch may still be processing earlier events.
- Return `Ok(())` after applying the event. A handler error ends the watch with the cursor and cause. Transport replacement preserves an in-flight handler. Dropping the watch can interrupt a handler at an await point. Any committed effects remain.
- A fresh watch uses `.after(saved)` to resume. A new producer generation rejects the old cursor.
- For durable effects commit `event.cursor()` with the effect. A validated saved cursor acknowledges progress even if no events follow. Each logical stream needs one processing consumer. Separate watches do not share consumer state.

| Processing | When full | Repeated positions within the watch |
|---|---|---|
| `best_effort` | Evict oldest | May repeat |
| `at_most_once` | Evict oldest | Skip |
| `at_least_once` | Refuse publication | May repeat |
| `exactly_once` | Refuse publication | Skip after success |

`Publishers` sends successive positions within each watch. [A custom feed can repeat a position](../rrpc-runtime/src/replay_tests.rs), which is where the last column matters.

Each event must fit one frame. A retained watch can send up to 32 events ahead while the handler processes them one at a time. Only successful processing releases history. Stop publishing and bound `rpc.flush().await?` with an application deadline before shutdown. It waits only for acknowledgements of retained events already accepted when the wait began.

When a topic's owner goes away, stop publishing and opening watches for that key. Call `rpc.retire(topic)?` to drop the log and end its watches. Outstanding retained events cause `Error::Conflict`. Flush them before retirement. Reusing the key starts a new generation. Keep topics across disconnects.

## Jobs and transfers

The [printer](examples/print-shop/tests/consumer/jobs.rs) composes the services in `rrpc-jobs` and `rrpc-transfers` using the public protocol API. Both packages can be used in a wire declaration without an async runtime. Job status and output have independent watches. Choose a typed handle with `Job::<K>::from_id(id)` and send it in the start command. The service supplies it in `Start<K>`. When joining an existing run, follow the handle the service returns. The service calls `Ledger::expire(now_ms)` to discard results 15 minutes after completion by default. Configure the interval with `set_retention`. For each job returned by `expire`, retire its output with `rpc.retire(JobsService::output(job.run()))?`. The application owns private execution state, saves the ledger when needed, enforces execution deadlines, checks access and confirms cleanup before reporting cancellation. A recovering executor reads the original absolute deadline with `Ledger::deadline_ms`.

Add `rrpc-transfer-store` where [bytes move](examples/print-shop/tests/consumer/print.rs). It reexports the wire types and provides `RangeRead`, `DownloadExt` and `upload`. Each download step advances one contiguous checkpoint or verifies and publishes the complete object. The [storage adapter](examples/print-shop/tests/consumer/disk.rs) supplies pinned local reads, durable offsets, an absolute deadline and a catalog. Save the local key so `Stored::reopen` can verify a local version after the remote lease expires.

Pass the resulting `Pinned` handle to `upload`. Keep it and the destination identity across retries. The adapter must keep the verified version immutable. The example copies the committed file to a private snapshot once per open. Upload retries reuse it without another full verification.

`Snapshot` and the sample upload `Receiver` keep bytes in memory. The host binds identities to authorized peers and operations, manages leases and persists receiver state before acknowledging uploads.

## Declaration errors

A finite read has no watch.

```compile_fail,E0599
#[rrpc::service]
trait Store {
    #[subscription]
    fn inventory() -> Snapshot<u64>;
}

fn follow(store: StoreClient) {
    let _ = store.inventory().watch();
}
```

A missing deadline fails during expansion.

```compile_fail
#[rrpc::service]
trait Store {
    #[rpc]
    fn read() -> Query<u64>;
}
```

Field numbers must be unique.

```compile_fail
#[rrpc::message]
struct Value {
    #[n(1)] old: u8,
    #[n(1)] new: u8,
}
```

Only event subscriptions declare processing.

```compile_fail
#[rrpc::service]
trait Store {
    #[subscription(processing = exactly_once)]
    fn read() -> State<u8, u8>;
}
```

Only calls can declare an ordering key.

```compile_fail
struct Edition;

impl rrpc::Domain for Edition {
    const NAME: &'static str = "edition";
    type Key = u64;
}

#[rrpc::service]
trait Press {
    #[subscription(processing = at_most_once, ordering = Edition(*item))]
    fn output() -> Events<u64, u64>;
}
```

An already admitted query or command cannot be forwarded.

```compile_fail
fn forward_query(cx: rrpc::Context, sent: rrpc::PendingQuery<u64>) -> rrpc::HandlerResult<u64> {
    cx.forward(sent)
}
```

```compile_fail
fn forward_command(cx: rrpc::Context, sent: rrpc::CommandReply<u64>) -> rrpc::HandlerResult<u64> {
    cx.forward(sent)
}
```

A command cannot be passed where a query is expected.

```compile_fail,E0308
fn need_query(call: rrpc::Query<u64>) {
    drop(call);
}

fn pass_command(command: rrpc::Command<u64>) {
    need_query(command);
}
```
