# Context, compacting and the cache

What fills up or runs out as a chat goes on, where each shows, and what each costs.

Antigravity supplies context window usage and, under a Google sign-in, account limits, without cache estimates. Codex supplies context window usage and any account limits its CLI reports. With a [ChatGPT plan connected to the hub](../../guides/connect-codex.md), choose **Manage usage** on the context card. `Compact` is offered only for an agent that supports it.

## The context's ring

A ring beside Send shows how full the agent's context is, filled clockwise from the top. It shows once the agent has said, so a new chat has none until its first turn starts.

Rest the pointer on it for its card:

- **How much is used,** as a share and a bar, such as `63% used`.
- **How much more it can take,** such as `153k until it compacts`, and what's used of how much, such as `313k/500k`.
- **What's in the context,** in the agent's own words, largest first, in tokens.
- **`Compact`.**

![The context's card, open above its ring](../../../spec/screens/context.png)

When something has made the context smaller than its model holds, the card says so, such as `Capped at 500k of 1M by your settings`.

## Compacting

Compacting swaps what the agent holds for a summary, and the agent carries on from that.

- **The agent compacts by itself** as its context fills.
- **`Compact`** on the ring's card compacts straight away.
- **`/compact`** typed in the composer does the same, with what follows it as what to keep, for an agent that reads it, as Claude does. Codex and Antigravity compact without it.

A compaction is a rule across the chat: `Compacted`, or `Compacted automatically`, then how many tokens the context went from and to, such as `226k → 9k tokens`, and how long it took. Click it for the summary the agent carries on from.

![A compaction opened to its summary](../../../spec/screens/compacted-summary.png)

While the agent compacts, the working line says `Compacting the conversation`.

Asked for while the agent is on a turn, it waits in the queue until the turn ends, and the button is off once one is queued. It's refused before the agent has had a turn, when there's nothing to compact. One that failed is a red line saying why.

## The account's limits

Two bars sit left of the ring: your account's weekly limit over its five-hour limit. Each empties as the limit is used. An account that reports one of them has one bar. Where an account has limits for groups of models, as Antigravity's does, the bars are those of the group the chat's model is in.

Their card says how much of each of the two is left, such as `96% left` of the `Weekly limit`, when it resets, and your plan. Below them, it lists the account's other limits on a line each, under the heading their provider gives them. Under the limits, it says whose account it is: the email, how it's logged in, and the model provider, or for a login you've added in [Settings](../settings.md#agents), the name you gave it.

![The limits' card, open above their bars](../../../spec/screens/usage.png)

- **A weekly limit for one model has a line on the card,** under `Weekly by model`. Using it up stops that model, unless your account has usage credits to spend on it, while the others go on, so choose another model to carry on meanwhile.
- **Credits have a line on the card with no bar,** when a Codex account has them: how many are left, or `Unlimited`.
- **A limit is the account's, not the chat's,** so chats under the same login show the same, unless their models are in different groups.
- **The bars follow what working agents report,** and are never more than about five minutes behind.
- **Nothing shows for an account with no limits,** or until an agent under the account has heard of one. Then the ring's card says whose account it is instead.
- **`Move`, beside whose account it is, moves the chat to another login you've added,** when there's one that works other than the one it's on. The chat runs under it from its next prompt, and stays on it until you move it again, whatever the default becomes. A chat whose agent is working asks first, since moving stops it. A chat on a login that has since ended or been disconnected can't start until you move it or renew the login.

![The menu of accounts to move the chat to](../../../spec/screens/usage-move-menu.png)

## The prompt cache

The model provider keeps what an agent's requests read and write for a while, so the next request needn't send it again. A prompt sent once that cache has expired writes the whole conversation to it again, which in a long chat is the most a prompt can cost.

### When it expires

- **A cache expires one lifetime after the agent's newest request,** an hour on a Claude account, since each request starts its time again.
- **A compaction leaves nothing cached,** and so does choosing another model, or the chat's agent starting again under another account, as it does after you move the chat, or once it's put on a default you add, since another account's cache may not hold the conversation.
- **It's about to expire with a quarter of its lifetime left:** 15 minutes for an hour's cache.

### Where it shows

| When | Where | What it says |
|---|---|---|
| Any time | The newest turn's card | How long the cache has left, such as `42 min left` |
| About to expire | The chat's tab, and its workspace's row in the sidebar | A clock, which says `Cache expires in 9 min` when pointed at |
| About to expire | Its workspace's row on Home | `Cache expires in 9 min` |
| About to expire | The line under the newest reply | A small wedge for what's left |
| Expired | Above the composer | `Cache expired 12m ago · this prompt writes 313k tokens again` |
| After a prompt that wrote it again | A rule in the chat | `Cache expired · 1h 20m idle · 313k tokens written again` |

![A chat whose cache has expired](../../../spec/screens/cache-expired.png)

- **Nothing says so while the agent works,** since each request keeps the cache warm.
- **A chat under 50k tokens says nothing but in its newest turn's card,** since writing that again costs little.
- **Once expired, the tab and the row say nothing,** since every cache expires sooner or later. The chat itself still says so.

### Switching models

While the cache is warm, pointing at another model in the picker says what switching costs, such as `Switching writes this chat's 313k tokens to the cache again`. Once it has expired, switching costs no more than staying, so the picker says nothing.
