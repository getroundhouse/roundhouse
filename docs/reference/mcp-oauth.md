# OAuth at public MCP servers

**An OAuth client ID identifies the application to one authorization server.** A person's approval gives that client access to a resource, such as Google Drive. Several resources can use the same client ID. Each authorization request names its resource and can ask for different scopes.

[MCP](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration) recommends using pre-registered credentials when available. Otherwise it prefers a client document to dynamic registration. Credentials belong to the exact issuer that issued them. Two issuers can share a host.

## What discovery tells a client

A 401 response can point to resource metadata. A server can also publish that metadata and let anyone list tools. The [issuer’s metadata](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration) tells the client whether it accepts a client document (`client_id_metadata_document_supported`) or offers dynamic registration (`registration_endpoint`). When it advertises neither, sign-in needs a registration obtained elsewhere. Failure to verify the issuer is a separate error.

[Scopes in a challenge](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#scope-selection-strategy) are required for the current operation. They can include scopes missing from the resource’s `scopes_supported` list. Without a challenge naming scopes, MCP recommends initially requesting the whole list if present, or omitting the parameter otherwise. The list gives identifiers and can include broad write access.

## Google Workspace

- **[Each product has a separate server](https://developers.google.com/workspace/guides/configure-mcp-servers).** The Google Cloud project must enable the relevant services. The OAuth client must have **Use this client for an AI-powered agent** selected. Google supports desktop and web clients.
- **Client IDs can be long.** [Google’s token verification example](https://developers.google.com/identity/sign-in/web/backend-auth) uses a 73-character ID. The part before `.apps.googleusercontent.com` distinguishes applications.
- **[Google shows a web client’s secret only when you create it](https://developers.google.com/identity/protocols/oauth2/web-server#creatingcred).** You can’t view or download it again.
- **The issuer identifiers differ by one slash.** [Drive](https://drivemcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1), [Gmail](https://gmailmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) and [Calendar](https://calendarmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1) name `https://accounts.google.com/`. Google's [OAuth](https://accounts.google.com/.well-known/oauth-authorization-server) and [OpenID Connect](https://accounts.google.com/.well-known/openid-configuration) documents both return `https://accounts.google.com`. [MCP discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery) requires the returned issuer to match the one used for discovery exactly. [Callback validation](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#authorization-response-validation) also prohibits trimming slashes from `iss`.
- **Google advertises S256 and both `client_secret_basic` and `client_secret_post`.** Its metadata lists neither a registration endpoint nor support for client documents.
- **The advertised scopes can grant more than the setup guide lists.** Drive advertises full `drive` access alongside the guide's `drive.readonly` and `drive.file`. [Google's scope reference](https://developers.google.com/workspace/drive/api/guides/api-specific-auth) describes the differences.
- **[Web clients default to online access](https://developers.google.com/workspace/guides/configure-mcp-servers#hourly-sign-in).** Google documents `access_type=offline` or the `offline_access` scope alongside an API scope. Its discovery documents omit that scope. Obtaining a new refresh token after prior consent can require `prompt=consent`.
- **A tool list is public.** Calling a tool requires a token. On `/mcp/v1`, a call can also return [a request for approval](https://developers.google.com/workspace/guides/mcp-elicitation) with `resultType: "input_required"`. The client submits the person's answer with the original request state. Where offered, `/mcp/v1self` limits tools and results. Policy can still require approval.

## Slack

- **[Slack requires a registered internal or Marketplace app](https://docs.slack.dev/ai/slack-mcp-server/).** Its [manifest](https://docs.slack.dev/reference/app-manifest/) has separate settings for MCP access and PKCE. Slack lists the user scopes each tool needs.
- **The issuer and token endpoint have different hosts.** An unauthenticated discovery request to `https://mcp.slack.com/mcp` gets a 401 pointing to [metadata for the host](https://mcp.slack.com/.well-known/oauth-protected-resource). The resource and issuer are both `https://mcp.slack.com`. The [issuer's metadata](https://mcp.slack.com/.well-known/oauth-authorization-server) sends the browser to `slack.com/oauth/v2_user/authorize` and the token request to `slack.com/api/oauth.v2.user.access`.
- **That 401 specifies no scopes.** The resource metadata lists 34 user scopes, ending with `users:read` and `users:read.email`. The list includes write access such as `chat:write`.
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
