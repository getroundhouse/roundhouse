# MCP server icons

[The lookup](../src/integration_icons.rs) uses a saved HTTPS address when the server supplies no icon. A label can be anything. On a host that also serves other products, check the path. Several Atlassian products share a server, so it gets the Atlassian mark.

## Artwork

The PNGs are square with transparent margins. Each is twice its display size, 28 pixels for a regular icon and 32 for a large one. To make one, render the SVG with `rsvg-convert` at that size, keeping its proportions, and centre it on a transparent square.

| Source | Files | License |
| --- | --- | --- |
| [SVG Logos](https://github.com/gilbarbara/logos/tree/875d71c5a8e4aa90a33f8b3ea15b8945de9cc183/logos) | The files below without a separate source | [CC0](LICENSE-CC0) |
| [Simple Icons](https://github.com/simple-icons/simple-icons/tree/5a24a8d9a23d62363d58df84e54682efb53eaa7c/icons) | `googledocs`, `googlesheets`, `posthog`, `stripe` | [CC0](LICENSE-CC0) |
| [ZenMux](https://github.com/ZenMux/zenmux-icons/blob/63db5f72313930276b46a576b960ad79c564ad2a/icons/artificial-analysis.svg) | Artificial Analysis | [MIT](LICENSE-MIT) |
| [SVGL](https://github.com/pheralb/svgl/blob/69f2cee92685f6e933ac7b1d9c9ba81c56568ca2/static/library/canva.svg) | Canva | [MIT](LICENSE-MIT) |
| [Upstash](https://github.com/upstash/context7/blob/bd79dd99ee929d0dacd0265d69255c8955529b11/public/context7-icon.svg) | Context7 | [MIT](LICENSE-MIT) |
| [Mobbin](https://github.com/mobbin/skills/blob/29833bd81a9d40dc35b95f5a591b4561787f040a/assets/logo.svg) | Mobbin | [MIT](LICENSE-MIT) |

In SVG Logos the file has the PNG's name with `.svg` in place of `.png`, with these exceptions.

- Asana, Browserbase, Cloudflare, Datadog, Exa, Firecrawl, Hugging Face, Linear, Miro, MongoDB, Neon, Notion, Postman, Slack, Supabase and Todoist take the `-icon` suffix.
- Gmail uses `google-gmail.svg`.

Artificial Analysis uses a white mark on its purple circle. The AWS lettering and the Linear and PostHog marks are white. Datadog uses purple (`#a46eea`) over white. Railway and Tavily use charcoal (`#1f1e1e`) over white. The fills for Exa, Docs, Sheets and Stripe are `#92a6ff`, `#6aa3f9`, `#4abd82` and `#a0a0ff`. Context7 and Mobbin omit the background rectangle and use a tighter view box.

The [file icons](../file-icons/) supply Docker, Figma, Firebase, GitLab, Google Cloud, Netlify, Playwright, Sentry and Vercel. The kit supplies GitHub.

## Where the addresses come from

Check the `remotes` in the publisher's [MCP Registry](https://registry.modelcontextprotocol.io/) entry or the service's setup instructions. These are the entries used here.

| Publisher | Registry entries |
| --- | --- |
| By domain | `ai.exa/exa`, `app.linear/linear`, `co.huggingface/hf-mcp-server`, `com.airtable/mcp`, `com.atlassian/atlassian-mcp-server` |
| By domain | `com.canva.mcp/mcp`, `com.cloudflare.mcp/mcp`, `com.figma.mcp/mcp`, `com.gitlab/mcp`, `com.mobbin/mobbin`, `com.neon/mcp`, `com.notion/mcp` |
| By domain | `com.posthog/mcp`, `com.postman/postman-mcp-server`, `com.railway/mcp`, `com.stripe/mcp`, `com.supabase/mcp`, `com.vercel/vercel-mcp`, `net.todoist/mcp` |
| On GitHub | `io.github.firecrawl/firecrawl-mcp-server`, `io.github.getsentry/sentry-mcp`, `io.github.miroapp/mcp-server`, `io.github.upstash/context7` |

The setup instructions cover the remaining addresses and regional variants.

- [Artificial Analysis](https://artificialanalysis.ai/data-api/docs/mcp), [Asana](https://developers.asana.com/docs/using-asanas-mcp-server), [AWS](https://docs.aws.amazon.com/general/latest/gr/aws-mcp.html) and [Browserbase](https://www.browserbase.com/mcp)
- [Cloudflare](https://developers.cloudflare.com/agents/model-context-protocol/mcp-servers-for-cloudflare/), [Datadog](https://docs.datadoghq.com/mcp_server/setup/), [Docker](https://docs.docker.com/dhi/tools/mcp/) and [Dropbox](https://help.dropbox.com/integrations/connect-dropbox-mcp-server)
- [GitHub](https://github.com/github/github-mcp-server/blob/main/docs/server-configuration.md), [Google Cloud and Firebase](https://docs.cloud.google.com/mcp/supported-products), [Google Workspace](https://developers.google.com/workspace/guides/configure-mcp-servers/) and [MongoDB](https://www.mongodb.com/docs/mcp-server/overview/)
- [Netlify](https://docs.netlify.com/build/build-with-ai/agent-setup-guides/agent-setup-overview/), [Playwright](https://github.com/mcp/com.microsoft/playwright-cloud-browsers), [Postman](https://learning.postman.com/docs/reference/postman-api/postman-mcp-server/postman-mcp-remote-server) and [Redis](https://redis.io/docs/latest/integrate/redis-mcp/remote-cloud-mcp/)
- [Slack](https://docs.slack.dev/ai/slack-mcp-server/), [Tavily](https://github.com/tavily-ai/tavily-mcp) and [Trello](https://support.atlassian.com/trello/docs/connect-trello-to-ai-assistants-with-trello-mcp/)
