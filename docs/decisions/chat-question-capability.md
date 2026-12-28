# Only the main agent can open a chat question

**Status** Decided. [Prompt delivery](prompt-delivery.md) supersedes the rules for queuing and withdrawing answers.
**First recorded** 2026-12-15.

An adapter claims [`ChatQuestions`](../../crates/protocol/src/capability/asking.rs) for a run when ordinary questions go through Roundhouse and only the main agent can ask them. A subagent that tries gets a refusal directing it to its parent. The parent can answer the subagent itself or ask the person.

The agent gets a receipt and can keep working or end its turn. The hub keeps the question with the chat and queues the answer as a prompt. A question can still be answered after the run that asked it ends.

The CLI can request its tools before the worker reports that the run started. The adapter makes the choice at launch and uses it both for discovery and for the run’s [capabilities](typed-capabilities.md). It checks who made each call. The [hub](hub-serves-roundhouse-tools.md) can enforce the restriction without knowing how a particular CLI identifies a subagent.

## Reading an old question

The hub records the question and its place in the chat when the main agent calls `ask_question`. A follower can read the question with `get_chat` and use `answer_chat_question` when the record says `can_answer`. Agents never receive a draft.

The [chat subscription](../../crates/hub/src/store/questions/mod.rs) carries open groups and their drafts. This lets a phone point to a question hundreds of events back without loading the intervening pages. Sending an answer clears its draft and queues one prompt in the same transaction. Until delivery the queue holds the answer. Removing that prompt reopens the original card.

After delivery, the subscription drops the group. An index pairs the two events so a page with the question can include the answer, even if the answer is many pages later. When a client already has the page, it updates the card as the delivery arrives. A read through an earlier point in the log leaves out later answers.

Stopping the agent leaves questions and drafts in place. Closing the chat clears its answer drafts. The questions are available again when the chat reopens.

## Alternatives

- **Reuse the waiting question capability.** A native request must be settled before the turn ends. Relaxing that rule would make it harder to detect a lost request. Native approvals and secret input still need the waiting path.
- **Introduce a general restriction on tools for subagents.** A general mechanism would still need a separate guarantee that ordinary questions use Roundhouse. A single contract covers both requirements and lets an adapter for an agent that has no children meet it directly.
