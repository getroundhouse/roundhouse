# The hub shares one shutdown deadline across all admitted Client 7 commands

**Status** Built.
**Decided** 2026-12-21. Implemented in [#4342](https://github.com/getroundhouse/roundhouse/pull/4342).

A Stop request can wake the hub's shutdown task before its handler returns. Closing the connection then can lose the Stop reply.

The hub shares one [`ServerDrain`](../../crates/rrpc/README.md#draining-commands) across loopback and paired Client 7 connections. rRPC registers command exchanges before dispatch or queueing. The shutdown task permanently closes admission and waits up to one second in total before stopping services. The Stop handler signals shutdown and returns because the wait includes its reply.

The caller closes its stream writer after reading the replies or giving up. Either way, the server can stop waiting for that reader. Closure alone proves neither receipt nor success.

## Chosen over

- **Wait only for Stop.** The same shutdown could interrupt a rename already admitted from another device. That client might lose the reply even if the rename took effect.
- **Wait for a local flush or a transport acknowledgment.** A flush can leave bytes buffered. A transport acknowledgment can arrive before the calling code reads the reply.
- **Add a reply acknowledgment to rRPC.** A new message could distinguish receipt from abandonment. The server needs only to give a waiting caller time to read, so the existing signal suffices without changing the wire format.

## What it costs

A slow reader can use the whole second. The hub then continues shutdown even if replies are outstanding. One shared deadline keeps the delay from growing with the number of clients.

Standalone queries and watches don't count. An ordered stream counts from its first admitted command until the burst ends, so a query sharing that stream can delay shutdown.

A successful Stop reply confirms acceptance. The hub can still be stopping workers when the reply arrives, so confirming process exit requires a separate check.
