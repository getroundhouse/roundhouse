# The caller owns an rRPC query and the connection owns an admitted command

**Status** Built.
**Decided** 2026-12-20. Implemented in [#4288](https://github.com/getroundhouse/roundhouse/pull/4288).

Dropping an independent query requests cancellation and immediately frees its local call slot. Dropping a command reply only ends the caller's wait. The connection continues its single attempt until a reply, failure, timeout or disconnect.

The service declaration determines ownership. The [generated client](../../crates/rrpc/README.md#unary-calls) returns `Query<T>` or `Command<T>`. Both are inert until `.enqueue()` or the first poll. On admission, the distinction carries through to `PendingQuery<T>` and `CommandReply<T>`. A helper expecting a query can't take a command with the same result type.

## Chosen over

- **Cancel every call on drop.** A connection can admit a terminal paste followed by Enter. Withdrawing just the paste when a view closes could submit the wrong text.
- **Finish every call.** A read that no view needs could occupy the last slot and prevent a fresh read.
- **Let each caller choose.** Two callers could give the same method different cancellation rules.

## What it costs

On a [shared ordered stream](../../crates/rrpc/README.md#ordered-calls), rRPC can skip an abandoned query before sending it. Once sent, the call keeps its slot while rRPC consumes the numbered reply. Closing the stream would interrupt other calls.

Blocking work can outlive a cancelled query. A command can take effect after a timeout, so a missing reply leaves the outcome uncertain.
