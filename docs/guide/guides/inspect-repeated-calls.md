# Inspect repeated tool calls

When the agent uses the same tool three or more times in a row, the chat shows one line with the tool’s name and a count, such as **×18**.

Click the line with the count to see the calls in order, indented below it. Click a call to see what the agent sent and what came back. Click the count again to close the group.

![Three Get workspace calls with the second one open](../../spec/screens/tool-repeated-open.png)

The inputs can differ. A message, a different tool or a change of server ends the group. A failed or denied call stays on a separate line so you can see what went wrong.

Use `Cmd-F` to find text in a [tool call](../reference/chats/what-a-chat-shows.md#tool-calls). Going to a match opens the group and the call.
