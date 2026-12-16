# Typed calls and subscriptions

Declare wire values with `#[rrpc::message]`. A field or variant keeps its number when renamed. Give each nested value its own declaration. `#[rrpc::message(transparent)]` encodes a single field directly.

[The print shop](examples/print-shop/src/catalog.rs) declares two services and combines them into a direction. The generated client, handler trait, dispatcher and method list share one declaration. Build the wire package with `rrpc` alone. Add `rrpc-runtime` and a transport where connections run.

## Connections

Agree on framing and authenticate the peer before creating a session. [The example](examples/print-shop/src/connection.rs) negotiates with ALPN. One accept loop reads the four-byte prefix and hands each stream to the same server. A pipe transport uses `rrpc_stdio::negotiate` with complementary sides.

A call spends its deadline in the queue, on the wire and in the handler. Pass `cx.deadline()` to `Client::until` on nested calls and share the deadline across retries in one wait. Only the caller retries. A new wait can reuse a saved prepared identity.

On one connection, calls in the same ordering domain serialize by key through handler completion. A new connection starts a new order. Previously submitted calls can still finish on the old connection. Drain them or reconcile uncertain outcomes before admitting dependent work on the replacement. A disconnect during a partial write can leave the outcome unknown.

Use `rrpc_runtime::register` to start required and optional subscriptions together. The optional result has its own wait. The host owns the handshake, groups readers by role and installs each receiver before publishing data. [The stock example](examples/print-shop/tests/consumer/setup.rs) exposes dependent calls only after required admission. The host serializes replacement with admission, checks `Watch::ready()` and applies the replacement baseline before resuming those calls. A readiness check alone cannot reserve a connection for dispatch.

## Receipts

Prepare a deduplicated command once. Keep its ID, exact inputs and target for a retry. Bind the key to the authenticated caller, target and qualified method. Reauthorize before lookup. Record the fingerprint, original outcome and revision with the change in one transaction.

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
