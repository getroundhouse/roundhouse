# Switch workspaces, run commands and search transcripts

Press `Cmd-K` to open the palette. Press Enter to go back to the workspace you just left. If you haven’t visited another workspace in this window, the palette offers recently active ones.

![Recent workspaces and quick actions in the palette](../../spec/screens/command-palette.png)

## Find a workspace or run a command

Type part of a title, workspace name, branch or linked pull request number. The palette searches across projects on this hub. **Showing all** includes archived workspaces each time you open the palette. The archive icon marks them. You can narrow the list to one project, choose **Only archived** or choose **Hiding archived**.

Matching active workspaces come first. Within each set, an exact workspace name, branch or pull request number comes before a partial match or a title match. Recency breaks ties. An exact command comes before partial workspace matches. For example, type `new workspace` and press Enter to open the creation dialog even if a workspace title contains those words.

Use the arrow keys to select a result. The footer tells you what Enter will do. Start with `>` to see only commands available where you are. Choose **Settings…** to open Settings.

Type `> hub` to cycle through hubs or choose another hub by name. The key beside a command runs it directly next time. Choose **Keyboard shortcuts…** to [look up a shortcut](../reference/keys.md) without running a command.

## Read an archived workspace

Choose an archived workspace in the palette to read it. Its history is read-only, and the workspace stays archived. You can find text with `Cmd-F` and copy what you need.

To work there again, choose **Restore workspace** where the composer usually sits. You get a fresh working environment with the same branch and chats.

![An archived workspace with Restore workspace in place of the composer](../../spec/screens/archived-workspace.png)

## Search transcripts

The **Search transcripts** row stays visible below the results. Choose it or press `Cmd-Enter` to search for the words you already typed, keeping the project and archive filters. If nothing else matches, the palette selects that row so you can press Enter. To start in transcript search, use `Cmd-Shift-K` or choose Search in the sidebar.

Search looks in prompts, proposal responses and final replies, including closed chats. Type words in any order. They must all appear in the same message. When you type several words, those with one to three letters must match whole words. For example, `MCP hub` finds “MCP on the hub” and “the hub’s MCP tools”. It skips “MCP on GitHub”. A single word can match part of a longer word.

Search ignores case and tries your spelling first. If fewer than three workspaces match within your project and archive filters, search also checks for typos. For example, `MPC hub` can find “MCP hub” and `workspce` can find “workspace”. Put the whole query in double quotes, as in `"MCP hub"`, to require that spelling, spacing and word order.

Each workspace has one row, with active workspaces first. Within each set, search favors the exact phrase, then whole words close together, then partial words and spelling corrections. The preview starts at the best match. The age in the row tells you when someone sent the newest match.

Click a workspace to preview the exchange around a match. In a narrow window, the preview takes the place of the list. You can also press `Cmd-Enter` to preview the selected result. Choose **Results** or press Escape to return to the list with the same workspace and message selected.

Use the arrows in the preview or `Cmd-G` and `Cmd-Shift-G` to move between matching messages in that workspace. The age and local time beside the author follow the highlighted message.

![Matching workspaces on the left and a highlighted exchange on the right](../../spec/screens/transcript-groups.png)

Press Enter from the list or choose **Go to message** in the preview to open the message in the chat. When the list and preview are side by side, you can also double-click the row. The chat highlights the matching words where they appear. For a proposal response, you land on the answer card. Use `Cmd-F` to find other matches in the chat.

Opening a result reopens a closed chat in an active workspace. In an archived workspace, it opens the same read-only view at the match. From the results list, Escape returns to the query and selection in the palette, or closes search if you opened it directly.
