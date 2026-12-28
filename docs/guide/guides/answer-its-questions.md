# Answer its questions

An agent can ask you a question and keep working. Answer where it asked, or send a separate message in the composer. Your message leaves the question open.

![Two questions in the chat, with the composer below](../../spec/screens/question-in-chat.png)

## Answer now or later

Choose an option or write your own answer. You can add a note to a choice. On desktop, click the answer field and hold Space to [dictate](dictate-a-prompt.md). Your draft in the composer stays separate.

**Recommended** marks an option the agent suggests. With checkboxes, the agent can recommend several options. You still choose each answer yourself.

When several questions share a card, choosing a numbered option takes you to the next unanswered question, going back to the start if needed. Checkboxes keep you on the same question so you can choose more than one.

Use the arrows on the card to review your answers or add a note. On desktop, the left and right arrow keys move between questions while the card has focus. In a text field, they move the cursor.

**Send answers** submits the whole card and skips the questions you left blank. You can answer separate cards in any order.

On desktop, after choosing an option or typing an answer, press **`Cmd-Enter`** to send that card. On Windows and Linux, press **`Ctrl-Enter`**. `Enter` starts a new line.

If part of a question card scrolls out of view, choose **Review** above the composer to return to the top of the card. For a card taller than the chat, **Review** disappears while the card fills the chat.

On a phone, if a blocked goal covers the questions, tap their title to bring them forward.

## When the agent withdraws a question

If the agent no longer needs an answer, it can withdraw the whole card. Open the line marked **Withdrawn** to read the questions and the agent’s reason. The card leaves **Review** and any draft on it is cleared without being sent.

Only the main agent in the chat that asked can withdraw the card. Once you or another agent sends an answer, the card can’t be withdrawn.

## After you send

Your answer goes ahead of queued prompts, even when the queue is on hold. If the agent has finished its turn, your answer can start another one.

If your answer never reaches the agent, the card comes back with it as a draft. If Roundhouse can’t confirm delivery, the card stays closed. The agent may have read your answer.

The question stays in the chat with a preview of your answer. For a card with several questions, the line shows how many you answered. Open the line to read the full questions and answers, including any you skipped.

You can also tell another agent which questions to answer for you. Follow its name beside the answer to open its chat. Only you can approve a plan or give an agent permission.

## In the composer’s place

Some tools need an answer before they can continue. When a question takes the composer’s place, your message waits behind it.

![A question from the agent, with choices](../../spec/screens/question.png)

- **Press a number** to choose that option.
- **Press `0`** to type your own answer, when the question allows it.
- **Press `Enter`** to go on to the next question without an answer, and to send once there's none.

When the agent asks several at once, a dot for each shows which have an answer, and the left and right arrow keys move between them. You don't have to answer them all: the send arrow works once any has an answer, and leaves the others out.

![Three questions, with the first answered](../../spec/screens/questions.png)

The `×` skips them all, and tells the agent to carry on if it can.

What you were typing in the composer isn't lost. It waits behind the question, and comes back when the question goes.

## An approval

In plan mode, an agent asks before a tool needs permission, such as a command that changes files. The request takes the composer’s place. The command appears below the reason for running it.

![A command waiting to be allowed, in a chat that's planning](../../spec/screens/approval.png)

- **Press `1` to allow it, or `2` to deny it,** then `Enter` to send.
- **Press `0` to say what to do instead, when offered.** What you type denies the request, and the agent is told in your words.

An agent with full access asks only about what its own CLI won't do unasked, such as a command that removes something it can't check. The request says why, and which subagent is asking, when one is. **Skip Claude's safety checks**, in [Claude Code settings](../reference/settings.md#agents), lets Claude's requests run without asking. Codex and Antigravity offer Allow and Deny for a tool's use; they do not offer a written reason for denial.

![A removal waiting to be allowed, asked about with full access](../../spec/screens/approval-full-access.png)

When several agents ask at once, each is asked in turn, and the bottom left says how many are waiting.

When the agent has worked out its plan, it asks you to approve it, on a card in the chat. Approving goes back to full access, and the agent carries the plan out.

[Full access and plan mode](../concepts/full-access-and-plan-mode.md) says why agents otherwise don't ask.

## While it waits

While a tool waits, the workspace title stays bright and the agent’s mark holds still. Other chats and workspaces carry on.

An ordinary answer you've started is kept by the hub, so it's there if you quit the app and come back, and wherever else the chat is open. A secret answer is masked, stays only in this window until submitted, and is omitted from the chat log.

[Questions and approvals](../reference/chats/questions-and-approvals.md) lists the keyboard shortcuts.
