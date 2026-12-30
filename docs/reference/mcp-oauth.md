# OAuth at public MCP servers

**An OAuth client ID identifies the application to one authorization server.** A person's approval gives that client access to a resource, such as Google Drive. Several resources can use the same client ID. Each authorization request names its resource and can ask for different scopes.

[MCP](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration) recommends using pre-registered credentials when available. Otherwise it prefers a client document to dynamic registration. Credentials belong to the exact issuer that issued them. Two issuers can share a host.

## What discovery tells a client

A 401 response can point to resource metadata. A server can also publish that metadata and let anyone list tools. The [issuer’s metadata](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration) tells the client whether it accepts a client document (`client_id_metadata_document_supported`) or offers dynamic registration (`registration_endpoint`). When it advertises neither, sign-in needs a registration obtained elsewhere. Failure to verify the issuer is a separate error.

[Scopes in a challenge](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#scope-selection-strategy) are required for the current operation. They can include scopes missing from the resource’s `scopes_supported` list. Without a challenge naming scopes, MCP recommends initially requesting the resource’s whole list if present, or omitting the parameter otherwise. The authorization server can list scopes for other resources.

## What a refusal tells the client

**A service can reject the whole request over one scope.** An [OAuth error redirect](https://www.rfc-editor.org/rfc/rfc6749#section-4.1.2.1) carries an `error` code and echoes the client’s `state`. The optional `error_description` and `error_uri` can give more context. No standard field identifies the offending scope. [MCP requires validating the response](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#authorization-response-validation) before acting on an error.

OAuth defines `invalid_scope` and `access_denied` for the authorization redirect. The [token endpoint](https://www.rfc-editor.org/rfc/rfc6749#section-5.2) has its own list, including `invalid_scope`, `invalid_client` and `invalid_grant`. Google and Slack also define codes whose meaning depends on the service.

| Signal | What it establishes |
|---|---|
| `invalid_scope` | An unknown or malformed scope can cause this. [Slack](https://docs.slack.dev/authentication/installing-with-oauth/#errors) also reports this for incompatible combinations. |
| `access_denied` | Either the person or the authorization server refused access. [Google](https://support.google.com/accounts/answer/16668185) includes accounts outside an app’s test group. |
| [Google’s `admin_policy_enforced`](https://developers.google.com/identity/protocols/oauth2/native-app#authorization-errors-admin-policy-enforced) | Workspace policy blocks access. An administrator can [restrict the app or individual scopes](https://support.google.com/a/answer/7281227). |
| [Slack’s `unapproved_scope`](https://docs.slack.dev/authentication/installing-with-oauth/#errors) | A published app requested a scope Slack hasn’t approved for it. |
| No redirect | The client can’t tell a browser error from an unfinished sign-in. Google documents user-facing errors at its authorization endpoint. A provider must avoid redirecting to an invalid URI. |

**A successful sign-in can grant less access than requested.** [Google supports partial consent](https://developers.google.com/identity/protocols/oauth2/resources/granular-permissions). An [OAuth token response](https://www.rfc-editor.org/rfc/rfc6749#section-5.1) must include `scope` if the grant differs from the request. Comparing the sets identifies missing grants. It doesn’t explain why they’re missing.

## What a missing scope does to a tool

**The server decides which tools to list.** [MCP allows the list to vary with the caller’s permissions](https://modelcontextprotocol.io/specification/2026-07-28/server/tools#capabilities). [FastMCP’s per-tool checks](https://gofastmcp.com/servers/authorization#component-level-authorization) hide a tool when the token lacks a required scope. A direct call then reports that the tool wasn’t found.

**A listed tool can still refuse a call.** [Google Workspace checks access when the client calls the tool](https://developers.google.com/workspace/guides/configure-mcp-servers#tool-call-errors). Gmail lists `send_message` and Drive lists `trash_file` even before sign-in. A missing scope can cause a 403 at call time.

## Form requests during a tool call

**The server can ask for input after sign-in.** In [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#capabilities), the client declares form support in `params._meta["io.modelcontextprotocol/clientCapabilities"]` on each request. An [initialization handshake](codex-cli.md#worker-tools-over-mcp) alone can leave a stateless server without that information.

A [result of `input_required`](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr) carries one or more requests in `inputRequests`. The server supplies the message, fields and choices. The client repeats the call with a fresh ID, the original arguments, any opaque `requestState` and the corresponding answers in `inputResponses`. An accepted choice carries the value from the schema. Only its label appears on the form. Declining or canceling sends no field values.

The worker [binds its local address](../../crates/worker/src/tools/proxy/server.rs) to the project server’s URL and sign-in or API key with an opaque identifier. A token refresh for the same sign-in preserves the address. Older hubs omit the sign-in ID, so the worker treats a changed token as a new account. Fresh calls still follow a change of URL or account. The [proxy](../../crates/worker/src/tools/proxy/forwarding.rs) refuses replies and continuations on the old address, including a retry after a 401. The agent needs the updated local address to continue a new form.

## Scopes at first contact

The first column links to each MCP server’s protected resource metadata. Discovery uses an unauthenticated `server/discover` request. The advertised count covers distinct entries in the resource’s `scopes_supported`, including `offline_access` where listed.

**These servers name the whole resource list in the initial challenge.** An operation can need more permissions later. [Cloudflare documents how a tool requests additional access](https://github.com/cloudflare/mcp) with `insufficient_scope`.

| MCP server | Scopes in the 401 | Advertised |
|---|---|---:|
| [Cloudflare](https://mcp.cloudflare.com/.well-known/oauth-protected-resource/mcp) | `user:read`, `account:read` | 2 |
| [Figma](https://mcp.figma.com/.well-known/oauth-protected-resource) | `mcp:connect` | 1 |
| [GitLab](https://gitlab.com/.well-known/oauth-protected-resource/api/v4/mcp) | `mcp` | 1 |
| [Linear](https://mcp.linear.app/.well-known/oauth-protected-resource/mcp) | `read`, `write` | 2 |
| [Notion](https://mcp.notion.com/.well-known/oauth-protected-resource/mcp) | `default` | 1 |
| [Todoist](https://ai.todoist.net/.well-known/oauth-protected-resource/mcp) | `data:read_write` | 1 |

**The issuer can publish a much longer list.** [Cloudflare’s issuer](https://mcp.cloudflare.com/.well-known/oauth-authorization-server) lists 405 scopes and [Todoist’s](https://todoist.com/.well-known/oauth-authorization-server) lists 40. An issuer can also advertise `offline_access` separately to request a refresh token.

**These servers leave the initial scope selection to the client.** Some return a 401 without a `scope` parameter. Others let anyone discover the server. Neither response says which permissions an individual tool needs. The [Artificial Analysis issuer](https://artificialanalysis.ai/.well-known/oauth-authorization-server) accepts client documents even though the MCP server gives no scope guidance in its challenge.

| MCP server | Discovery | Advertised | What the list includes |
|---|---|---:|---|
| [Artificial Analysis](https://mcp.artificialanalysis.ai/.well-known/oauth-protected-resource/mcp) | 401 | 4 | `language:read`, `media:read`, `hardware:read` and `offline_access` |
| [Asana](https://mcp.asana.com/.well-known/oauth-protected-resource/v2) | 401 | 1 | `default` |
| [Atlassian](https://mcp.atlassian.com/.well-known/oauth-protected-resource/v2/mcp) | 401 | 42 | Jira deletion and management, writes across products and `offline_access` |
| [Canva](https://mcp.canva.com/.well-known/oauth-protected-resource/mcp) | 401 | 16 | Writing designs, assets and comments |
| [GitHub](https://api.githubcopilot.com/.well-known/oauth-protected-resource/mcp/) | 401 | 10 | The [read-only endpoint](https://api.githubcopilot.com/.well-known/oauth-protected-resource/mcp/readonly) lists the same scopes, including `repo` and `write:packages` |
| [Hugging Face](https://huggingface.co/.well-known/oauth-protected-resource/mcp) | 200 | 7 | `read-mcp`, `write-repos` and `jobs` |
| [Miro](https://mcp.miro.com/.well-known/oauth-protected-resource) | 401 | 4 | `boards:read`, `boards:write`, `openid` and `email` |
| [Sentry](https://mcp.sentry.dev/.well-known/oauth-protected-resource/mcp) | 401 | 9 | Six write scopes, including `project:write` and `event:write` |
| [Slack](https://mcp.slack.com/.well-known/oauth-protected-resource) | 401 | 34 | Eleven write scopes, including `chat:write` |
| [Stripe](https://mcp.stripe.com/.well-known/oauth-protected-resource) | 401 | 1 | `mcp` |
| [Supabase](https://mcp.supabase.com/.well-known/oauth-protected-resource/mcp) | 401 | 13 | `database:write` and `secrets:read` |
| [Vercel](https://mcp.vercel.com/.well-known/oauth-protected-resource) | 401 | 1 | `openid` |

[Box](https://mcp.box.com/.well-known/oauth-protected-resource) and [HubSpot](https://mcp.hubspot.com/.well-known/oauth-protected-resource) also return a 401 without scopes. Box omits `scopes_supported` and HubSpot returns an empty list. Both leave room for permissions configured when registering a client.

## Google Workspace

**Google answers discovery publicly for all five servers below.** Each returns HTTP 200 without a challenge. The [setup guide](https://developers.google.com/workspace/guides/configure-mcp-servers) lists scopes to configure in Google Cloud. The MCP resources also advertise broader and overlapping alternatives.

| MCP server | In setup guide | Advertised | Extra access available |
|---|---:|---:|---|
| [Drive](https://drivemcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) | 2 | 3 | Full `drive` access alongside `drive.readonly` and `drive.file` |
| [Docs](https://docsmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) | 4 | 5 | Full `drive` access |
| [Sheets](https://sheetsmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) | 4 | 5 | Full `drive` access |
| [Gmail](https://gmailmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) | 4 | 20 | [Full mailbox access](https://developers.google.com/workspace/gmail/api/auth/scopes), including permanent deletion |
| [Calendar](https://calendarmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) | 4 | 12 | [Sharing and deleting calendars](https://developers.google.com/workspace/calendar/api/auth) |

- **[Google Auth Platform controls the name on the consent screen](https://support.google.com/cloud/answer/15549049).** The client ID selects a Google Cloud project. Its branding applies across the project’s OAuth clients. External apps in production need verification for everyone to see their app name or logo.
- **[Each product has a separate server](https://developers.google.com/workspace/guides/configure-mcp-servers).** The Google Cloud project must enable the relevant services. The OAuth client must have **Use this client for an AI-powered agent** selected. Google supports desktop and web clients.
- **Client IDs can be long.** [Google’s token verification example](https://developers.google.com/identity/sign-in/web/backend-auth) uses a 73-character ID. The part before `.apps.googleusercontent.com` distinguishes applications.
- **[Google shows a web client’s secret only when you create it](https://developers.google.com/identity/protocols/oauth2/web-server#creatingcred).** You can’t view or download it again.
- **The issuer identifiers differ by one slash.** [Drive](https://drivemcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1), [Gmail](https://gmailmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) and [Calendar](https://calendarmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) name `https://accounts.google.com/`. Google's [OAuth](https://accounts.google.com/.well-known/oauth-authorization-server) and [OpenID Connect](https://accounts.google.com/.well-known/openid-configuration) documents both return `https://accounts.google.com`. [MCP discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery) requires the returned issuer to match the one used for discovery exactly. [Callback validation](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#authorization-response-validation) also prohibits trimming slashes from `iss`.
- **Google advertises S256 and both `client_secret_basic` and `client_secret_post`.** Its metadata lists neither a registration endpoint nor support for client documents.
- **[Drive distinguishes reading every file from managing every file](https://developers.google.com/workspace/drive/api/guides/api-specific-auth).** The `drive.file` scope lets the app create files and modify files shared with it. Adding `drive` extends management to all the user’s Drive files.
- **[Web clients default to online access](https://developers.google.com/workspace/guides/configure-mcp-servers#hourly-sign-in).** Google documents `access_type=offline` or the `offline_access` scope alongside an API scope. Its discovery documents omit that scope. Obtaining a new refresh token after prior consent can require `prompt=consent`.
- **A tool list is public.** Calling a tool requires a token. On `/mcp/v1`, a call can also return [a request for approval](https://developers.google.com/workspace/guides/mcp-elicitation) with `resultType: "input_required"`. The client submits the person's answer with the original request state. Where offered, `/mcp/v1self` limits tools and results. Policy can still require approval.

## Slack

- **[Slack requires a registered internal or Marketplace app](https://docs.slack.dev/ai/slack-mcp-server/).** Its [manifest](https://docs.slack.dev/reference/app-manifest/) has separate settings for MCP access and PKCE. Slack lists the user scopes each tool needs.
- **The issuer and token endpoint have different hosts.** An unauthenticated discovery request to `https://mcp.slack.com/mcp` gets a 401 pointing to [metadata for the host](https://mcp.slack.com/.well-known/oauth-protected-resource). The resource and issuer are both `https://mcp.slack.com`. The [issuer's metadata](https://mcp.slack.com/.well-known/oauth-authorization-server) sends the browser to `slack.com/oauth/v2_user/authorize` and the token request to `slack.com/api/oauth.v2.user.access`.
- **Tools need different subsets of the list.** Slack lists `search:read.files` for searching files, `files:read` for reading them and `chat:write` for sending a message.
- **The metadata lists only `client_secret_post` and supports S256.** Slack also documents [public desktop clients using PKCE](https://docs.slack.dev/authentication/using-pkce/). Enabling PKCE makes the app public and requires Slack support to undo. The desktop flow uses user scopes and permits refresh without a client secret.
- **The [user token endpoint](https://docs.slack.dev/reference/methods/oauth.v2.user.access/) returns a top-level bearer token.** Its documented errors include `bad_client_secret` and `invalid_refresh_token`. A response with `ok: false` carries the error in the body.

## Other registration and discovery cases

The metadata describes what the server advertises. A registration endpoint can still refuse a particular app.

| Service | What differs |
|---|---|
| [Asana](https://app.asana.com/.well-known/oauth-authorization-server) | Offers neither automatic method. Lists both client secret methods and S256. |
| [Notion](https://mcp.notion.com/.well-known/oauth-authorization-server) | Advertises support for client documents and dynamic registration. Roundhouse prefers the document and uses [its public URL](https://getroundhouse.dev/oauth/client.json) as the client ID. |
| [Stripe](https://mcp.stripe.com/.well-known/oauth-authorization-server) | Offers registration and lists only `none` for token endpoint authentication. The issuer includes a path. |
| [Supabase](https://api.supabase.com/.well-known/oauth-authorization-server) and [Figma](https://api.figma.com/.well-known/oauth-authorization-server) | Offer registration and list only `client_secret_basic` and `client_secret_post`. |
| [GitHub](https://github.com/.well-known/oauth-authorization-server/login/oauth) | Offers neither automatic method. Omits token endpoint authentication methods, for which [RFC 8414](https://www.rfc-editor.org/rfc/rfc8414#section-2) specifies Basic by default. [OAuth Apps](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps) take a secret on code exchange and allow loopback redirects. |
| [Atlassian](https://mcp.atlassian.com/.well-known/oauth-protected-resource/v2/mcp) | The v2 server advertises 42 scopes, including `offline_access`. Its issuer supports the client document and dynamic registration. |
| [Azure DevOps](https://mcp.dev.azure.com/.well-known/oauth-protected-resource) | Names an issuer ending in `/organizations/v2.0`. The [OpenID configuration](https://login.microsoftonline.com/organizations/v2.0/.well-known/openid-configuration) returns an issuer ending in `/{tenantid}/v2.0` and omits the PKCE methods. |
