# Only the person resends a prompt the agent may have acted on

**Status** Decided.
**First recorded** 2026-12-28.

A prompt in the chat proves the hub saved it. The agent may never have received it, or it may already have changed files before the hub hears back. Automatically sending it again could repeat the action.

## Who can say what happened

The hub owns one queue per chat. A queued prompt stays editable. Sending makes it pending and records it in the log. The hub saves the handoff before offering the prompt to the worker. Stop withdraws pending input and holds the editable queue.

The chat, the agent process and the turn can change independently. A prompt can wait for an agent to start. A restart can open a conversation without starting a turn. A turn can end while a command keeps running.

A [worker reply](../../crates/protocol/src/worker/executions/service.rs) confirms admission. The worker reports acceptance by the agent separately, through the same ordered stream that reports turn endings and exits. A turn can end while a prompt is awaiting an answer.

- **Known miss.** A prompt the hub knows it never handed over can go when eligible.
- **Same worker.** After reconnecting, read through the worker's report of outstanding commands. Wait for any answer it still owes. If the worker never got the prompt, the hub can offer it again.
- **Lost evidence.** If the hub confirms worker loss or agent exit with a handoff unresolved, keep the prompt and its files available for deliberate resend. Stop can withdraw a prompt and still leave its delivery uncertain.

## Answers to chat questions

The hub submits an answer ahead of the editable queue. Sending closes the card, clears the draft and submits the prompt in one transaction. A definite miss reopens the card with the answer as a draft. Uncertain delivery leaves the card closed.

## Alternatives

- **Replay after a timeout.** A prompt ID lets the hub recognize a repeated submission. The agent may already have acted and a replacement worker has no record of that action.
- **Wait for the agent before acknowledging Send.** A disconnected worker could hold the caller indefinitely. The hub can already tell the caller that it saved the prompt.
