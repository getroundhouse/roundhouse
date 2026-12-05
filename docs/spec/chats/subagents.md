# Subagents

The agent can hand part of its work to a subagent. The chat stays a conversation between you and the agent, and each subagent's work is one click away, in a tab.

- **When the agent starts a subagent, the chat shows one line for it.** The line says what the subagent is for, which kind of agent it is, which model it runs on, and how many calls it has made so far.
- **Opening that line shows what the subagent was asked, and its report once it's done.** The report is shown in full, because it's what the agent read and acted on. While the subagent is still working, the line opens to its most recent calls.

  **Subagents: one finished, opened to its report, and one at work, opened to what it's done lately.** *Unconfirmed.*

  ![Two subagents' calls, opened: one to its report and one to what it's done lately](../screens/tool-subagent.png)

- **A subagent's calls show in the subagent tab, not in the chat.** Several subagents can work at once, and one can make hundreds of calls. In the chat, they would bury the conversation.
- **An Open button on the subagent's line opens the subagent tab.** The tab is a page about that one subagent: the chat it came from, what it's for, whether it's working or finished, then everything it did in order, and its report. *Not built:* the tab saying which subagent started this one (#451).

  **The subagent tab on a subagent that finished.** *Unconfirmed.*

  ![The subagent tab on a subagent that finished](../screens/subagent-tab.png)

- **A workspace has one subagent tab.** Opening another subagent shows it in the same tab, as the file tab does with files, so following subagents doesn't fill the tab bar. The tab closes when its chat closes, because closing a chat stops its subagents.
- **A subagent that's given more work stays the same subagent.** It keeps its line in the chat and its tab, and the report shown is always its newest one.
- **When the agent messages a subagent, waits for one or stops one, the chat names that subagent.** The line says `Message`, `Wait for` or `Stop`, then what the subagent is for, and has the same Open button.
- **Subagents look the same whichever agent started them.** Antigravity doesn't report what its subagents do, so its subagents have no Open button and no tab, rather than a tab with nothing in it.
