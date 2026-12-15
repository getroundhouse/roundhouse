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

Search looks for the text you typed, ignoring case, in prompts, proposal responses and final replies. It includes closed chats. Each workspace has one row. The age under the match count tells you how long ago someone sent the newest matching message.

Click a row to preview the exchange around a match. Use the arrows in the preview or `Cmd-G` and `Cmd-Shift-G` to move between matching messages in that workspace. The age and local time beside the author follow the highlighted message.

![Matching workspaces on the left and a highlighted exchange on the right](../../spec/screens/transcript-groups.png)

Double-click the row, click **Go to message** or press Enter to open the message in the chat. The chat highlights the matching words where they appear. For a proposal response, you land on the answer card. Use `Cmd-F` to find other matches in the chat.

Opening a result reopens a closed chat in an active workspace. In an archived workspace, it opens the same read-only view at the match. Escape from search goes back to the query and selection in the palette, or closes search if you opened it directly.
