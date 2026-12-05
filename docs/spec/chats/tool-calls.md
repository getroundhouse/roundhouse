# Tool calls

When the agent runs a command, reads a file or uses any other tool, the chat shows a line for it. These lines let you follow what the agent did and check it, without reading JSON.

## Every call

- **Every tool call is one line in the chat, and every line has the same parts.** It has an icon, a few words for what the agent did, and the one detail that matters. For a command, the detail is the command. For a file, it's the file's name. So a run of calls reads as a list of what happened.
- **Clicking a call opens it where it is, to show what it did.** A command opens to the command and what it printed. Long output scrolls inside its block, and once you reach the end of the block, scrolling moves the chat again.
- **An opened call always says something.** When there's nothing to show, the call says that in words. A command that printed nothing says `No output`, so a call that finished doesn't look as if it never answered.
- **A call that failed says so before you open it.** A red line under the call says how it failed, such as `Exit 1`, and gives the first line of the error. Opening the call shows the whole error.

  **An edit and a search that failed, opened to all of what went wrong.** *Unconfirmed.*

  ![An edit and a search that failed, opened](../screens/tool-failures.png)

- **Everything a tool sent back to the agent can be seen in the chat.** A result that arrives long after its call gets a line to itself, labelled `Output`. When a tool sends back something Roundhouse has no drawing for, the chat shows it as plain text.
- **You can select and copy the text inside an opened call, along with the replies around it.** Dragging from one reply into the next selects the opened call between them too. *Not built:* selecting some of what a call shows, such as a diff (#291, #1063).
- **A call shows what the agent did, even when it used a command to do it.** When the agent runs `cat a.rs`, the chat shows "Read" and the file, as it does when the agent uses its tool for reading files. A command that only searches shows as a search. A request for permission still shows the command, because the command is what will run.
- **A call never shows what Roundhouse doesn't know.** A web search that didn't report how many pages it found shows no count. When an agent leaves something out, such as how many lines it read, the call leaves it out too.
- **Calls look the same whichever agent made them.** A chat reads the same way after you switch from Claude to Codex.

## Each kind of call

Each kind of call has a file, and every one of those files has the same entries, in this order. What every call does is above, and a kind's file doesn't say it again.

| Entry | What it says |
|---|---|
| On its line | What the call's line says, after its icon |
| Opened | What clicking the call shows |
| Only this kind | What this kind of call does that no other does. A kind with nothing leaves it out |

| File | Covers |
|---|---|
| `chats/tool-calls/commands.md` | Shell commands |
| `chats/tool-calls/file-calls.md` | Reading, writing and editing files |
| `chats/tool-calls/searches.md` | Searching the workspace's files |
| `chats/tool-calls/web-calls.md` | Searching the web and fetching pages |
| `chats/tool-calls/image-calls.md` | Images a call read or made |
| `chats/tool-calls/advisor-calls.md` | Asking the advisor |
| `chats/tool-calls/other-tools.md` | MCP servers' tools, and any tool with no drawing |
