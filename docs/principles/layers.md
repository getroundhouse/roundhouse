# Crates and layers

The [layer dependency test](../../tools/policy/tests/policy/dependencies/layers.rs) checks the dependency graph. See [the parts](parts.md) for process boundaries.

## Dependencies

- `protocol` and `terminal-state` have no I/O or UI. Only workers and test harnesses build `terminal-state` and Ghostty. Clients render rows without needing Zig.
- `hub` and `worker` communicate only through the worker protocol. Neither depends on the other. The hub also excludes `agents`. `apps/daemon` builds the hub. `apps/worker` builds the worker without the hub, CLI or DuckDB.
- Clients reach the hub through `protocol`. They never depend on `hub`, `github`, `tool-sign-in`, `tool-server-http`, `worker`, `agents` or `providers`.
- In the product, keep GPUI and gpui-kit in `client-transcript`, `client-ui`, `dictation-ui`, `terminal-view`, `code-view`, `image-view`, `look` and the graphical apps.
- `test-hub` connects `hub`, `client-core` and `test-worker`. `test-worker` implements the worker protocol in memory without depending on `hub` or `client-core`.
- Use the harness only in tests and the Mac design tools. On macOS, `scenes` may depend directly on `test-hub`. The only tools that may reach it through `scenes` are `board` and `boards`.

## rRPC services

Keep each domain's service trait, messages and delivery guarantees together in `protocol`. Use a lightweight shared crate for independent reuse or when the dependency rules require it. Each direction chooses its services. The receiving process implements the handlers.

[Keep rRPC reusable](../../tools/policy/tests/policy/dependencies/rrpc.rs). Its crates exclude app code and GPUI. Keep `protocol`, `rrpc` and `rrpc-core` free of Tokio, transports and `rrpc-runtime`. Screens use generated clients without depending directly on the runtime or transports.

## Clients

**Each app owns its [Tokio runtime](../decisions/client-runtime.md)** and passes a handle to shared code. `client-dial` opens connections. `client-core` hosts an [rRPC session](../../crates/client-core/src/client/lists.rs) for one authorized hub and device. Reconnecting preserves clients and watches. Changing either identity or revoking access ends the session.

**Use typed calls as soon as the connection authenticates.** Wait for legacy records only where a feature needs them. Keep shared logic and error messages in `client-core`, independent of GPUI. [Views](../standards/gpui.md) draw state and forward input.

Only desktop and the CLI build `local-hub` to start a local hub. Neither `client-core` nor the iPhone app starts processes or depends on `local-hub`, `process` or `private-files`.

Keep shared [device state](state.md) in `client-core`. When an optional subsystem owns its data and its lifetime, keep its storage in that subsystem so other clients can leave out its dependencies.

`client-ui` draws shared workspace and chat controls. `client-transcript` draws chat history and its texts, including proposals and questions.

**One viewer per content kind, shared by every host.** A file tab, reply or proposal supplies the source and chooses a fitted or expanded view. The viewer owns rendering and interactions so zoom, scrolling and keys agree everywhere. Put it in a crate every host can use.

## Telemetry

- Declare client events, spans, metrics and allowed attributes in `telemetry.json` beside the code that emits them. Share one file across a crate or feature. Register each file in [`client-signals`](../../crates/client-signals/src/registry.rs) so the hub can describe signals without linking UI or audio code.
- `telemetry-sdk` sets up logging and OpenTelemetry. It provides the signal types, filters client exports using the producer's declarations and [decodes supported OTLP structures](../../crates/telemetry-sdk/src/client/decode.rs). It has no runtime dependencies on other workspace crates.
- `client-telemetry` selects paired hubs and owns the SQLite queue, retries and eviction. It uses `client-core` to observe reconnects and schedule calls on authenticated connections. Clients that only need `client-core` can omit the queue and SQLite.
- `hub` authenticates peers and handles RPCs. `hub-telemetry` checks delivery limits and OTLP structure independently of the signal catalog. It can check whether a registration still holds without depending on `hub`. It converts observations to Arrow and owns the DuckDB database, queries, summaries and retention.
- `protocol` defines messages, receipts and shared delivery limits. See [observability](observability.md) for routing and privacy.

## Audio and video

Keep these crates independent of UI and async runtimes so any client can use them. The table lists the allowed direct dependencies within the Cargo workspace. *Unconfirmed.*

| Crate | May depend on |
|---|---|
| `dictation` | `model-asr-nemotron`, `models`, `sound` |
| `speaking` | `phonon`, `sound` |
| `model-asr-nemotron`, `phonon` | `models` |
| `models` | `fetching` with `download` |
| `sound` | `now-playing` |
| `fetching`, `now-playing` | None |

`client-core` decides which replies to read, reports playback progress and controls the conversation bar. Keep audio out of it so the CLI builds no voice. `conversation` connects this logic to `speaking` and fetches Phonon's files on first use. It depends only on those two crates and their dependencies, and brings in no separate async runtime (only Tokio transitively through `client-core`). *Unconfirmed.*

`video` has no runtime dependency on another workspace crate. Only its build script uses `libvpx-build` to compile libvpx. *Unconfirmed.*

## Hub and worker operations

Handlers in `hub::server` and `worker::serve` parse a request, call one operation and map its result. Operations hold the logic, one module per area. Keep SQL with the crate that owns the database. Use `hub::store` for the hub's SQLite database and `hub-telemetry` for telemetry. Keep calls to outside systems in [integrations](outside-systems.md). Reuse types across layers when the meaning is unchanged.

In rRPC, [application refusals](protocol.md#mutations) belong in the service's result. Reserve `rrpc::Error` for call failures. In JSON, use `protocol::client::ApiError`. Callers and tests match `code`. Reserve `message` for people. Add a code only when callers must distinguish a condition.

Keep lower-level errors when conversion would lose the cause. Centralize each crate's error mapping and log `Internal` failures there with their source.
