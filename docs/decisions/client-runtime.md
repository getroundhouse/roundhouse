# Each client app owns one Tokio runtime for its connections and background work

**Status** Built.
**Decided** 2026-12-20. Implemented in [#4291](https://github.com/getroundhouse/roundhouse/pull/4291).

The desktop app, the iPhone app and the CLI each create a [multithreaded Tokio runtime](../../crates/client-dial/src/runtime.rs). Each app passes a handle to the dialer and shared client code. Connections to different hubs share the runtime.

GPUI handles drawing, input and UI state. Tokio can finish a command while the desktop UI thread waits during Quit. The app decides [which work to wait for](../standards/concurrency.md#what-shutdown-waits-for) and how long to give it.

All three clients already use Tokio for transport. Using it in `client-core` lets them share background operations. The rRPC service declarations and generated interfaces stay independent of Tokio, so other executors can poll replies while `rrpc-runtime` drives the exchange.

## Chosen over

- **A global runtime hidden in the dialer.** The dialer knows when a connection closes but can't coordinate shutdown with work the app needs to finish across connections.
- **A thread per call.** Each outstanding reply would tie up a thread even while the network was idle.
- **Running shared operations on GPUI.** The CLI would need a UI dependency or a separate implementation.

## What it costs

Building `client-core` alone brings in Tokio. A handle doesn't keep the runtime alive, so the app must wait for important async work before shutting it down. Tokio's shutdown timeout bounds the wait for blocking work and gives async tasks no extra time.
