# Typed calls and subscriptions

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
    #[rpc(timeout = Duration::from_secs(3), retry = safe)]
    fn price(id: u64) -> Query<u64>;
}

#[rrpc::protocol(profile = Shop, caller = Side::Initiator)]
trait ToShop: Prices {}
```

Use `Side::Responder` for calls back to the initiator. Omit `caller` for a symmetric direction. Put application guarantees on the profile type as ordinary constants or traits.

**Start once per transport.** Give `rrpc_runtime::Connection::<Shop>::builder(transport)` a negotiated transport. Attach the authorized router with `.serve(ToShop::server(handler))`, or omit it for an outgoing-only connection. Call `.start()?` on the runtime or `.start_on(handle)?` from another thread. The runtime checks the profile and side before dispatch. Keep the connection alive. Each `PricesClient::new(connection.client::<ToShop>()?)` shares the outgoing session and its admission limits. Either peer can serve and call at the same time.

- Iroh supplies the authenticated key and selected ALPN. Pass `rrpc_iroh::Iroh::new(raw)` for a dedicated connection. If the host accepted a stream to check access on first use, pass it through `.with_accepted(stream)` with its prefix unread. The runtime handles it like every other stream, checking each prefix independently.
- For a trusted pair of pipes, use `rrpc_stdio::negotiate_profile::<Shop>` with complementary sides and a peer identity supplied by the host. Choose the preface before sending bytes. Version 2 checks the profile identifier. The original `negotiate` function keeps the version 1 preface for peers that only agree on multiplexing and sides.

**Lifetime.** `connection.closed().await` returns the local reason once incoming tasks have ended. After transport loss the host can supply a new builder to `connection.replace(...)` for the same authorized peer, side, profile, limits and history. Attach the new router and choose the send policy again. Existing watches can follow a replacement. Pending commands stay on the old connection. A different scope or history needs a fresh connection and baseline. Explicit `connection.close(reason)` or dropping the owner ends recovery, even if a caller keeps a client.

**Compression.** A profile with `.zstd()` requires both peers to read plain and Zstandard frames. Sending defaults to plain. Each side can choose `.with_compression(Compression::Zstd)` independently. Keep secrets separate from peer-controlled data. The [print shop tests](examples/print-shop/tests/consumer/duplex.rs) exercise the same profile over both adapters.

For an existing protocol that dispatches its own streams, keep using `Session`, `Server` and the negotiated settings on each `Pipe`.

Roundhouse offers `rrpc_zstd_v1` on paired connections, including direct LAN paths. The hub declines on loopback. Either peer can omit the field to keep the original framing.

With this option, the high bit of the four-byte big-endian length marks one independent Zstandard frame. The other bits count the following bytes. The Zstandard header must give the decoded size. Both sizes must fit the frame limit. Snapshot pagination and retry fingerprints use the original bytes. Profiles reserve the upper four bits for the encoding and limit frames to less than 256 MiB. Plain frames have tag 0 and Zstandard frames have tag 8. Compression and decompression share a process-wide limit of one blocking job per available CPU, including work that outlives a cancelled wait.

## Unary calls

A generated method returns an inert `Call<T>`. Await it for `Result<T>`. Use `.with_reply()` to keep the full `Reply<T>`, including any committed revision. The same wire reply serves both. A generic function taking a future can use `.into_future()`.

A synchronous producer can call `.enqueue()?` to reserve capacity, a place in order, the connection and the deadline immediately. Otherwise admission happens on first poll. Spawning independent tasks does not establish submission order. Hand each successful `Pending<T>` to its consumer before submitting the next call. An admission error sent nothing for that attempt. It leaves earlier submissions intact.

Create the session on its runtime or supply the runtime handle once with `Session::with_executor`. The runtime drives admitted work even if the consumer drops the handle. Await it or call `.wait()` on a dedicated blocking thread. A missing reply leaves the effect uncertain. Only the caller retries.

The method timeout bounds how long the original caller waits from submission. Shorten it with `.until(deadline)`. Local queueing and forwarding consume that budget. Each sender passes the remaining duration to the next peer. Carry `cx.deadline()` into nested calls and keep the same deadline across retries in one wait.

Each receiver measures the remaining duration from the request's arrival. Transit time still counts against the caller's wait, so a remote handler can start after the caller times out. A timeout neither cancels the work nor makes it safe to replay. Follow the method's retry policy and reconcile uncertain effects.

## Ordered calls

Declare `ordering = Printer(id)` to serialize by that domain and key on a connection. [The print queue](examples/print-shop/tests/consumer/queue.rs) sends a burst through a relay over Iroh and stdio. Only submit ahead if the next action makes sense independently of the previous result.

A unary handler returns `HandlerResult<T>`. Use `cx.reply(value)`, `cx.committed(value, revision)` or return a stored reply with `Ok(reply.into())`. A local handler holds its turn through completion. A timeout can leave its effects uncertain.

A direct relay may return `cx.forward(destination.print(id, page))` after authorizing the destination. Only the returned instruction takes effect. The dispatcher checks the same ordering key, call kind and retry policy, caps the deadline and admits the downstream call before releasing the turn. The original caller gets the downstream reply. Use this only for ordered calls without deduplication. If a local commit depends on the answer, await it inside the handler.

When authorization depends on a specific connection, keep that session fixed from the access check through downstream admission. The dispatcher admits the call after the handler returns. For example, on reconnect publish a new client with its own session and let each handler keep the client it authorized. Calling `Session::replace` on the shared session in that interval could route an authorized call to a different connection.

Both peers must agree to ordered calls. Each active key uses one duplex stream. The receiver checks consecutive request numbers and dispatches in stream order. Replies carry those numbers and may return out of order. A blocked reply write can delay other replies on that key. Each key can use up to `calls - 1` slots to leave room for another. With one slot only one call can run. Dropping a handle frees no slot.

The first request the server understands establishes the ordering key. An unknown method or unreadable arguments get a numbered `Unsupported` without running a handler. Later requests can still use that method with different arguments. A gap in the numbers or a conflicting key ends the burst.

When the server lacks capacity for a numbered request, it returns `Overloaded` for that request without running its handler. Earlier calls keep their replies and the key remains usable. An initial unnumbered `Overloaded` refuses the whole burst before dispatch. If the client loses that refusal, it cannot tell whether the work ran. An unnumbered failure after a numbered reply is a protocol error.

If a reply exceeds the frame limit before writing starts, the server sends `TooLarge` with the same number when the smaller failure fits the remaining budget and frame limit. The handler may already have taken effect. A partial write stops the sequence.

An expired request still waiting to be written takes no number. A gap, lost stream or timeout after sending stops the sequence. Several effects may already have happened. Replace the connection and reconcile before admitting dependent work. Nothing moves pending input to the replacement. Once every answer has arrived, the next burst can use a new stream.

The session remembers each stopped key until replacement and refuses new calls on it with `Disconnected`. Active and stopped keys together can occupy at most `Limits::calls` entries. If all entries are occupied, another key gets `Overloaded` even when call slots are free. Replacing the connection clears these entries. The host must still reconcile uncertain effects.

A reply with a valid frame and matching number completes its turn even if the caller cannot decode the value. That caller receives `Error::Malformed`. A broken frame or unknown number leaves the order uncertain and stops the key. Neither error triggers a retry.

## Subscriptions

Use `#[subscription] fn inventory() -> Snapshot<Stock>;` for a paged state read that ends after one value. The handler returns `Feed<Stock, ()>`. The caller uses `.snapshot()`. For a typed refusal before registration, declare `Admission<Snapshot<Stock>, Reason>`.

Both deadlines start at submission. The open timeout covers registration or refusal. The read timeout includes registration, the baseline and every page. A method can override the read timeout with `#[subscription(read_timeout = SCAN_LIMIT)]`.

Use `Feed::new(value, through)` when the encoded baseline is ready by `cx.open_deadline()`. This cutoff includes time spent receiving and dispatching the request. For a slower scan, check access and install the receiver first, then return `Feed::deferred(scan()).follow(next)`. The future has until `cx.deadline()` to yield `rrpc::Result<(S, u64)>` with the snapshot and its position.

Only use `deferred` on a profile where both peers understand `Registered`. The runtime sends it before polling the future. Both `snapshot()` and `watch()` wait for the complete baseline. A failed scan returns its error. The server drops the pending future when it sees the stream close or the read deadline expires.

Use `rrpc_runtime::register` to start required and optional subscriptions together. The optional result has its own wait. The host owns the handshake, groups readers by role and installs each receiver before publishing data. [The stock example](examples/print-shop/tests/consumer/setup.rs) exposes dependent calls only after required admission. The host serializes replacement with admission, checks `Watch::ready()` and applies the replacement baseline before resuming those calls. A readiness check alone cannot reserve a connection for dispatch.

## Shared views

For a state or live subscription, implement `rrpc::Apply<Change>` on its snapshot beside the declaration. Consumers that need a shared copy can add `rrpc-views` and import `ViewExt`. The [catalog](examples/print-shop/src/catalog.rs) keeps the current title. [Two readers](examples/print-shop/tests/consumer/main.rs) share each complete value.

`let (view, driver) = catalog.titles().view().await?;` opens the watch. For a service that can refuse, match `Admission` to obtain the pair. The host schedules the driver once on its executor and keeps it running. Dropping the last view stops the driver.

Clone the view for independent observers. Read `current()` after subscribing and after each `changed()` notification. Slow observers skip intermediate values. Each publication shares one immutable value, its applied revision and its freshness.

Each batch or progress update normally clones the snapshot once because the previous publication stays readable during application. Changes to a clone must leave published values intact. For large snapshots, share immutable parts so that copying the snapshot stays cheap.

Use `.at_least(revision)` before opening or `wait_through(revision, deadline)` on a consumer thread. A local timeout leaves a committed write intact. During watch recovery, the last value remains visible but stale until a complete replacement passes `validate`. A failed change ends the driver. Reopen to recover.

A host can create `View::new()` before connecting. Schedule the future returned by `view.connect(read.view())` on each new session. A new session can supply a lower revision unless the read specifies a minimum. Call `disconnect()` for a transient interruption and `invalidate(error)` before changing authenticated peers, callers or access scopes.

## Receipts

Use the generated `prepare_rename` to keep a deduplicated command's exact inputs and ID, including its issue time. The prepared value holds no connection. Use `.send_on(&client)` to construct a new call on a compatible client for the same target. A new wait can supply a new deadline. Bind the key to the authenticated caller, target and qualified method. Reauthorize before lookup. Record the fingerprint, original outcome and revision with the change in one transaction.

`Operation::resolve` checks fingerprints and invokes an application transaction. The store protects sensitive reply bytes and retains receipts for seven days from the later of issue and commit. The application owns rollback, publication and any external effects.

## Recovery

A snapshot consumes one baseline. A watch registers once, returns the initial value and follows changes. Supply another authenticated connection to `Session::replace` to recover watches. A replacement includes the prior lower bound. Advance local visibility only after applying an update.

An explicit open returns the typed `Admission` when a service can refuse. A refusal during automatic recovery ends that watch with `Error::Unavailable`. The last delivered position stays unchanged and the reader stays unready. Open explicitly to obtain the current reason.

A state or live feed installs its receiver before capturing the baseline. Return `Error::Lagged` on overflow. The runtime discards partial pages and requests a fresh baseline. Silence is valid after recovery. Each partial frame has a deadline.

An event reader resumes after its contiguous delivery cursor. Outboxes retain independently through a receiver restart while the producer survives. A lost generation stops replay. The receiver commits inbox state with its local effect before explicitly releasing a prefix. Reading events never releases them.

Strict event ordering requires `at_least_once` or `exactly_once` so every predecessor remains available. Independent feeds can also use `best_effort` or `at_most_once`.

When constructing an outbox, give it the storage budget and delivery limits separately. The frame limit must fit every supported reader and server for the life of the retained source. The host chooses this limit in advance. Each retained event must fit one complete update frame. Use a transfer for larger bytes.

For a retained history larger than the snapshot limit, use `.after(cursor).process_with(commit).watch()`. The callback validates and commits each event using the generated method policy and returns the durable contiguous cursor. The initial wait covers the entire opening target. On timeout, reload the cursor from storage and retry. Catching up through part of the history leaves the reader unready. Each later callback has the configured I/O timeout.

## Jobs and transfers

The [printer](examples/print-shop/tests/consumer/print.rs) composes the services in `rrpc-jobs` and `rrpc-transfers` using the public protocol API. Both packages can be used in a wire declaration without an async runtime. Job status and output have independent watches. The application saves the ledger, enforces execution deadlines, checks access and confirms cleanup before reporting cancellation. A recovering executor reads the original absolute deadline with `Ledger::deadline_ms`.

Add `rrpc-transfer-store` where bytes move. It reexports the wire types and provides `RangeRead`, `DownloadExt` and `upload`. Each download step advances one contiguous checkpoint or verifies and publishes the complete object. The [storage adapter](examples/print-shop/tests/consumer/disk.rs) supplies pinned local reads, durable offsets, an absolute deadline and a catalog. Save the local key so `Stored::reopen` can verify a local version after the remote lease expires.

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
    #[rpc(retry = safe)]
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

A lossy feed cannot share a strict ordering key.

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

An already admitted call cannot be forwarded.

```compile_fail
fn forward(cx: rrpc::Context, sent: rrpc::Pending<u64>) -> rrpc::HandlerResult<u64> {
    cx.forward(sent)
}
```
