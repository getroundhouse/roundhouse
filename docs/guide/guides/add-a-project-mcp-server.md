# Add an MCP server to a project

Give a project's agents access to tools such as Linear or Sentry. Add the server once for all the project's workspaces, including workspaces you create later and ones that run on another machine.

> [!WARNING]
> Updating the hub removes MCP servers that were available to every project, along with their saved keys and sign-ins. Servers added to individual projects stay connected. Before updating, make sure you have the URLs and can get a key or sign in again. Then add each server to the projects that need it.

## Connect a server

1. Open **Settings** and choose your [project](../concepts/projects.md) under **Projects**.
2. Choose **MCP servers** → **Add server**. [Find a service or paste a server URL](find-an-mcp-server.md). Click the matching service or give a custom server a name. For a service from the catalog, click **Edit** to change its name, address or authentication method.
3. Choose how to connect.
   - **Sign in** opens your browser directly when the service accepts Roundhouse or lets it register automatically. If you need a registered app, [choose a client and permissions](use-an-oauth-client.md) first. Check the service and account before you approve. Roundhouse adds the server to the project you started from when you finish signing in.
   - **Key** sends a key with each request. Paste it in **Key** and change **Header** if the service asks for a different one.
   - **None** connects without credentials.
4. For **Key** or **None**, choose **Add server**. If the server doesn't list its tools, you can correct the details and try again or choose **Add anyway**.

Settings and the chat use the same icon. When a chat in the project reports an icon from the server, Roundhouse uses it. Otherwise it looks up a logo by URL and shows a plug if it has no match. Renaming the server keeps its icon.

Open [the plug beside Send](../reference/chats.md#the-chats-mcp-servers) to check which tools a chat can use. It also lists built-in servers and any servers the agent's CLI provides separately.

In a Claude Code chat or a new Codex chat, a tool can [ask for details in a form](../reference/chats/questions-and-approvals.md#requests-from-mcp-servers). In full access, Codex accepts confirmations with no fields automatically.

## Common server URLs

The catalog includes these services. Follow the service’s setup guide to check what you need before signing in.

| Setup guide | Server URL |
|---|---|
| [Artificial Analysis](https://artificialanalysis.ai/data-api/docs/mcp) | `https://mcp.artificialanalysis.ai/mcp` |
| [Figma](https://developers.figma.com/docs/figma-mcp-server/remote-server-installation/) | `https://mcp.figma.com/mcp` |
| [GitHub](https://github.com/github/github-mcp-server/blob/main/docs/remote-server.md) | `https://api.githubcopilot.com/mcp/` |
| [Gmail](https://developers.google.com/workspace/guides/configure-mcp-servers) | `https://gmailmcp.googleapis.com/mcp/v1` |
| [Google Calendar](https://developers.google.com/workspace/guides/configure-mcp-servers) | `https://calendarmcp.googleapis.com/mcp/v1` |
| [Google Docs](https://developers.google.com/workspace/guides/configure-mcp-servers) | `https://docsmcp.googleapis.com/mcp/v1` |
| [Google Drive](https://developers.google.com/workspace/guides/configure-mcp-servers) | `https://drivemcp.googleapis.com/mcp/v1` |
| [Google Sheets](https://developers.google.com/workspace/guides/configure-mcp-servers) | `https://sheetsmcp.googleapis.com/mcp/v1` |
| [Linear](https://linear.app/docs/mcp) | `https://mcp.linear.app/mcp` |
| [Notion](https://developers.notion.com/guides/mcp/get-started-with-mcp) | `https://mcp.notion.com/mcp` |
| [Sentry](https://docs.sentry.io/product/sentry-mcp/) | `https://mcp.sentry.dev/mcp` |
| [Slack](https://docs.slack.dev/ai/slack-mcp-server/) | `https://mcp.slack.com/mcp` |

## Use separate accounts

You can call a server **Linear** in two projects and sign in to a different account in each. Add it separately in each project, even if the URL is the same. Changing the sign-in in one project leaves the other alone.

Within one project, give each account a distinct name so agents can tell them apart. For example, use **Linear Work** and **Linear Personal**.

The hub keeps the key or sign-in. Project settings control which tools a chat gets directly. [Agents on the same hub](../concepts/orchestration.md) can still ask a chat in another project to use its tools.
