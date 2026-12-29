# Watch context and limits

Three things run out in a long chat: the agent's context, your plan's limits, and the prompt cache. In a Claude chat, the composer shows the first two, and the chat says when the third is about to cost you. Antigravity shows context usage and, under a Google sign-in, the limits of each group of models, without prompt cache estimates. Codex shows context usage and any limits its CLI reports. With a [ChatGPT plan connected to the hub](connect-codex.md), use **Manage usage** on the context ring’s card to see your limits in ChatGPT.

## How full the context is

A ring beside Send fills as the agent's context does. Rest the pointer on it for a card that says:

- **How much is used,** such as `63% used`.
- **How much more it can take** before the agent compacts, such as `153.5k until it compacts`.
- **What's in it,** largest first.

![The context's card, open above its ring](../../spec/screens/context.png)

## Compact when you choose

When a context fills, the agent compacts by itself: it swaps what it holds for a summary, and carries on. You can do that sooner, at a moment that suits the work:

- **`Compact`,** on the ring's card.
- **`/compact`,** typed in the composer. What follows it says what to keep, such as `/compact keep the failing test's output`, for an agent that reads it, as Claude does.

While the agent works, either one waits in the queue, and the agent compacts once its turn ends.

A compaction shows in the chat as a rule, with how many tokens the context went from and to. Click it to read the summary the agent carries on from.

![A compaction someone asked for, and the turn after it](../../spec/screens/compacted.png)

It's refused while the agent is on a turn.

## What's left of your plan

Two bars left of the ring show your account's weekly limit over its five-hour limit, each emptying as the limit is used. Rest the pointer on them for how much of each is left, when it resets, and the account's other limits.

![The limits' card, open above their bars](../../spec/screens/usage.png)

A limit is your account's, not the chat's, so chats under the same login show the same bars. With limits for groups of models, as on Antigravity, a chat shows the bars of the group its model is in. Under them, the card says whose account it is.

## Move a chat to another account

Once you've added a Claude or Codex login in [Settings](../reference/settings.md#agents) that the chat isn't on, `Move` beside whose account it is moves the chat to another, such as when its account is close to a limit. With no bars, it's on the ring's card.

![The menu of accounts to move the chat to](../../spec/screens/usage-move-menu.png)

The chat carries on under the account you chose from its next prompt, and stays on it until you move it again, whatever the default becomes. A chat whose agent is working asks first, since moving stops it. Each chat moves on its own, and a new chat is put on the default. For Claude, the menu says how much of each account's week is left, so you can move the chat to one with room.

## When an account uses its reserve

If you’ve [reserved part of an account’s week](../reference/settings.md#reserve-part-of-an-accounts-week), the weekly bar beside Send turns amber when only the reserve remains. Rest the pointer on the bars or Tab to them to check the remaining amount and reset time.

Automatic skips this account for new chats. This chat can continue. To keep the reserve for yourself, choose **Move** in the card. You’ll see **Move** when another login is available.

![The amber weekly bar and the usage card explaining the reserve](../../spec/screens/usage-in-reserve.png)

## When the prompt cache expires

The model provider keeps what an agent's requests have read for a while, so the next request needn't send it all again. On a Claude account that lasts an hour from the agent's last request.

A prompt sent after the cache has expired writes the whole conversation again, which in a long chat is the most a prompt can cost. Coming back to a 300k-token chat just after its cache expired costs about what 40 prompts would while it's warm.

So a long chat says when that's coming:

- **About to expire:** a clock on the chat's tab and on its workspace's row, with 15 minutes to go. Point at it for how long is left.
- **Expired:** a line above the composer, such as `Cache expired 12m ago · this prompt writes 313.5k tokens again`.

![A chat whose cache is about to expire](../../spec/screens/cache-expiring.png)

What to do about it is yours to judge. If you'll want the chat again, send its next prompt before the clock runs out. If the cache has already expired and the work has moved on, a new chat is often the cheaper way to carry on.

Sending a prompt to another model writes the conversation again too, since a cache belongs to one model. The picker says so before you switch. Running under another account can write it again too, as a chat does when it next starts after you move it, or once it's put on a default you add.

A chat under 50k tokens says nothing of its cache but in its newest turn's card, since writing that again costs little.

[Context, compacting and the cache](../reference/chats/context-compacting-and-the-cache.md) has every rule.
