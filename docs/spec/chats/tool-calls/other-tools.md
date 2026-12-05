# Other tools

A tool Roundhouse has no drawing for, such as an MCP server's, or one an agent adds later. Its call still reads in words.

- **On its line:** the tool's name in plain words, then the MCP server it's from, then the most telling thing the agent sent it. A call to `create_issue` says "Create issue". When the agent described the call, the description comes first.
- **Opened:** what the agent sent, as JSON, then what came back. This is the only place a call shows JSON.

  **Tools with no drawing made for them: one from an MCP server opened, one that failed, and a built-in one.** *Unconfirmed.*

  ![Other tools, one opened to its input and output](../../screens/tool-any.png)

- **Only these calls:** a call to an MCP server you added in Settings shows the name you gave that server, and the new name after you rename it. A call that only one agent has is titled for what it does, so when Antigravity schedules a prompt, the call says `Schedule a prompt`.
