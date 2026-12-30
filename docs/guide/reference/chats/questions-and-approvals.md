# Questions and approvals

What an agent or an MCP server can ask you, and how to answer.

## Questions

A question in the chat leaves the composer free. **Review** counts every question on cards that are partly or entirely out of view. A tall card counts as visible while it fills the chat. Choose **Review** to jump to the top of a card. On a phone, tap the title behind a blocked goal to bring the questions forward.

An agent can mark one numbered option or any number of checkboxes as **Recommended**. This leaves the question unanswered until you choose an option or write an answer.

Choosing a numbered option takes you to the next unanswered question on the card. Use the left and right arrow keys to move between questions when the card has focus. In an answer or note, those keys move the cursor.

**Send answers** or `Cmd-Enter` on the focused card sends all its answers. Questions you leave blank count as skipped. To skip the whole card, choose **Skip** or **Skip all**. See [Answer its questions](../../guides/answer-its-questions.md).

An agent can [withdraw a question](../../guides/answer-its-questions.md#when-the-agent-withdraws-a-question) it no longer needs. The first question stays in the chat with **Withdrawn** and a count of any other questions on the card.

Stopping the agent keeps an unanswered card and your draft. Your answer doesn’t wait for the queue, even one that’s on hold. If it never reaches the agent, the card comes back with your answer as a draft. Closing the chat clears your draft. Reopen the chat to answer.

## Questions in the composer’s place

Some tools wait for an answer. Your draft and attachments stay behind the question until you answer or skip it.

![A question from the agent, with choices](../../../spec/screens/question.png)

It shows one question at a time: its header and text, then each option on a numbered row with what it means under it, and, when another answer is allowed, a last row, `0`, to type it into.

### Keys

| Key | What it does |
|---|---|
| A number | Chooses that option |
| `0` | Goes to the row for typing an answer |
| Left and right arrows | Move between questions, when there are several |
| `Enter` | Goes to the next question without an answer, and sends once there's none |
| Escape | Cancels active dictation first; otherwise leaves the typing row |

The question takes the keys when it comes. When it's just come, keys do nothing until half a second passes without one, so the end of something you were typing can't answer it by accident. Choosing with the pointer works at once.

To dictate an ordinary written answer, focus its text field and hold Space or `Option-Space`. Questions have no microphone button. Finalized words select and save the written answer as typing does, and Enter waits for the last live words; Send returns when dictation ends. See [Dictate a prompt](../../guides/dictate-a-prompt.md). Secret answers do not support dictation.

### Several questions

With more than one, a dot for each sits at the bottom left, filled once it has an answer. Where a question takes several answers, a check marks each one chosen.

![Three questions, with the first answered](../../../spec/screens/questions.png)

- **The arrow sends once any question has an answer or live dictated words,** and leaves out the ones without.
- **The `×` skips them all,** and tells the agent to carry on if it can.
- **Questions waiting are asked in turn,** oldest first.

### Once answered

Secret answers are masked while typed, never restored from a draft, and omitted from the chat log. A question that only allows choices has no field for a typed answer.

An ordinary answered question is a line in the chat where the agent asked it: `Asked`, each question's header, and what was answered. Click it for the whole question. One nobody answered says `Not answered`.

![Answered questions, opened](../../../spec/screens/question-answered-opened.png)

## Approvals

An agent in plan mode asks before a tool needs permission. An agent with full access asks only about what its own CLI won't do unasked in any mode, such as a command that removes something it can't check, and Claude can allow those automatically with **Skip Claude's safety checks** on in [Claude Code settings](../settings.md#agents). Codex's plan mode uses a read-only sandbox, Antigravity's asks before edits and commands, and both hold a completed plan for approval before implementation.

Codex and Antigravity offer Allow and Deny for tool approvals, without a field for a written denial.

The request takes the composer’s place. The same keys work here.

![A removal waiting to be allowed, asked about with full access](../../../spec/screens/approval-full-access.png)

- **Its header says what the call is,** such as `Command` or `Edit`, or the tool's name where it has no kind, with the MCP server it's from, by the name you gave it if it's one of Roundhouse's, such as `Create issue · GitHub (Northwind)`. Then it says what the subagent that asks is for, when one does.
- **Under what the agent says it's for is the command, whole.** A long one scrolls. An edit, or a file to write, shows what it would change, under the file's path. A patch of several files, as Codex makes, says how many, and shows each file's path over what it would change. A fetch or a search shows its main input, such as a URL. A tool with no kind, such as an MCP server's, shows its whole input, as JSON.
- **Under that is why the agent asks,** in its own words, when it says.
- **`1` allows it and `2` denies it,** and `Enter` or the arrow sends what's chosen.
- **`0` goes to the row for saying what to do instead, when the agent accepts a written denial.** What's typed there denies the request, and the agent is told in those words. `Enter` there sends only what's typed, so it never allows.
- **Typing anything else takes back what's chosen,** so a sentence meant for the composer can't allow a command.
- **With more requests waiting, the bottom left says how many,** and each is asked in turn.

![A request with what to do instead typed, and more waiting](../../../spec/screens/approval-denying.png)

Once answered, a request leaves the call's own line in the chat. One you denied says `Denied` under it, with what you said, if anything. A subagent's call is in its work, so the chat says what was denied and for whom, such as `Denied Bash for Check 1`.

When its plan is ready, the agent asks you to approve it, on a card in the chat. Approving goes back to full access.

## Requests from MCP servers

In a Claude Code or Codex chat, an MCP server can ask you to fill in a form. For example, a mail server can offer to send a message or save it as a draft. Check the server name, the message and any preselected answers.

Claude Code shows **Confirm** for a request with no fields. **In full access, Codex accepts that request automatically.** Older Codex chats can also decline forms with fields without showing them. Start a new Codex chat to use forms.

Antigravity doesn’t pass the form to Roundhouse. In full access, it can accept a request with no required fields without asking you. If the server requires an answer, the call can fail.

If an older app shows a notice in place of the form, open the same chat in an updated app to answer, or stop the turn to dismiss the request.

- **For a single required choice, selecting an answer sends it immediately.** The first answer appears beside **Decline**. Use the arrow to see the others. If the first answer is too long to fit, **Choose** opens the full list. An answer can grant permission for future calls.
- **Submit** sends your answers on forms with editable fields. Choose one numbered option or check several boxes. Correct marked fields before submitting.
- **Yes** and **No** are separate choices for an optional yes-or-no field. Select your choice again to leave the field unanswered.
- **Decline** refuses a form. **Cancel** or the close button dismisses it. Neither sends your field values.
- **Review** above the composer takes you to a request that’s out of view. With several waiting, the count covers those out of view and the arrow points toward the next one. You can keep typing in the composer while a request waits.

Roundhouse saves submitted answers in the chat. Anyone who can read the chat can expand the row to see them. Don’t enter passwords, keys or payment details. Roundhouse keeps unfinished answers on this device only while the form is open. If the call ends before you answer, the request expires.

The line in the chat shows your decision and the server name the agent recorded. Check the tool’s result to see whether the action succeeded. If the server address, account or API key changes while you’re answering, Roundhouse withholds the reply. Restart the agent and ask again.

## While an agent waits

- **Its title is bright,** in its chat's tab and on its workspace's row, until it's answered, whether or not it's showing.
- **Its mark holds still,** and the working line goes, since what it asks says it's your turn.
- **A notification says `Waiting on you`,** if you're elsewhere.
- **Ordinary answers you've chosen and typed are kept by the hub,** so it's there when the app opens again, and wherever else the chat is open. A choice made there makes the panel here ignore keys for half a second, so an Enter you meant for your own choice can't send it.
