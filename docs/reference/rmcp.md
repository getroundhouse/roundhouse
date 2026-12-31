# Tool changes over HTTP with the Rust MCP SDK

Observed with [`rmcp` 3.13.0](https://github.com/modelcontextprotocol/rust-sdk/tree/c0bce99bd8ac5b0f2b7cebe5fb35d4b66bde357a/crates/rmcp) in process, with synthetic requests. The server advertised `tools.listChanged` and used `StreamableHttpService`, `LocalSessionManager` and `with_json_response(true)`. For how agents respond, see [Codex](codex-cli.md) and [the Claude CLI](claude-cli.md).

## Which connection carries a notification

- **[2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)** — With legacy sessions enabled, `initialize` returned `Mcp-Session-Id`. A GET with that ID carried `notifications/tools/list_changed` from the server's `Peer`. Both `initialize` and `tools/list` answered over SSE. A GET or `tools/list` without the ID got HTTP 400.
- **With legacy sessions disabled**, the same handshake and list answered with JSON and needed no session ID. An ordinary GET got HTTP 405.
- **[2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions)** — With legacy sessions enabled, `server/discover` and `tools/list` still answered with JSON and needed no session ID. The POST for `subscriptions/listen` stayed open. Its first event acknowledged only the supported part of the requested filter. Both that event and the change notification carried the request ID in `_meta["io.modelcontextprotocol/subscriptionId"]`. Dropping the response body cancelled the subscription.

## What survives decoding

- **A call's `claudecode/toolUseId` reached `RequestContext.meta`.** The HTTP service rejected `tasks/cancel` with `taskId` and the tasks extension but no `Mcp-Name` with HTTP 400 and error `-32020`. Adding the matching header reached the cancellation handler and got HTTP 200.
- **Decoding and re-encoding a tool list as `ListToolsResult` preserved its input schema and tool `_meta`.** It dropped unknown fields added directly to a tool and to the list result.
- **The notification types work with default features off.** Using `SubscriptionFilter::supported_by` and setting the subscription ID on each notification produced the same JSON as the HTTP service. For the 2025 GET, the tool change carried no subscription ID.

## Running the server without HTTP

[`serve_directly`](https://docs.rs/rmcp/latest/rmcp/service/fn.serve_directly.html) runs a `ServerHandler` without waiting for a handshake. [`OneshotTransport`](https://docs.rs/rmcp/latest/rmcp/transport/struct.OneshotTransport.html) supplies one incoming message. The caller supplies the protocol version in the peer information for each request.

- **Each ordinary request worked in a fresh service.** The handler received `initialize` with client information, `server/discover`, `tools/list` in both versions and `tools/call`. With HTTP headers checked separately, the same cancellation request without `Mcp-Name` reached the handler.
- **One incoming message can produce several outgoing messages.** For `subscriptions/listen` the receiver yielded an acknowledgment and later a tool change. The service remained active until cancelled.
