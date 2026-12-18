# Use your own OAuth client for an MCP server

An OAuth client identifies an application you registered with a service. You can use one Google client for Drive, Gmail and Calendar in the same project. You sign in to each server separately and choose which permissions to request.

> [!NOTE]
> OAuth settings require a desktop app and hub connected over Client 7. If the settings are missing, update both.

## Start with Sign in

[Choose a service or paste its URL](find-an-mcp-server.md). Click **Sign in** to request all the permissions the server lists. Open **OAuth settings** first if you want fewer.

Roundhouse checks how the service handles sign-in. For example, Notion can identify Roundhouse from its [public client document](https://getroundhouse.dev/oauth/client.json). You go straight to Notion in your browser to sign in and approve access. You don’t need to create a Notion app or enter a client ID.

Some services let Roundhouse register itself when you sign in. If the service needs a client you registered, Roundhouse opens **OAuth settings** before opening your browser.

For [Google Workspace](https://developers.google.com/workspace/guides/configure-mcp-servers), enable the services in your Google Cloud project and select **Use this client for an AI-powered agent** for your OAuth client. For [Slack](https://docs.slack.dev/ai/slack-mcp-server/), use an app configured for MCP. A public Slack app with PKCE enabled uses its client ID alone.

### Which name will Google show?

Google uses the app name from the Google Cloud project that owns your client ID. **Client name** in Roundhouse is a label for your project. If you don’t recognize the app on Google’s consent screen, check the client ID before approving access.

For a Google Cloud project dedicated to Roundhouse, open [Google Auth Platform → Branding](https://console.developers.google.com/auth/branding), check the selected project and set **App name** to **Roundhouse**. This setting applies to every OAuth client in that Google Cloud project. [Google may require verification](https://support.google.com/cloud/answer/15549049) before everyone sees the new name.

## Review OAuth settings

When adding or editing a server, click **OAuth settings** to review its client and permissions. Roundhouse checks the service first. If it can’t verify the service, check the server URL before trying again.

The first row shows which client you’ll use. The second shows which permissions you’ll request for this server. You can change either one and return to the same screen. Check the server address and the OAuth issuer, the service that handles sign-in, before continuing.

## Choose a client

- **Add** opens the form when you need a registered client and the project has none for this issuer. If the service asks for a redirect URI, copy it into the application’s settings. Include the port and path. Give the client a name you’ll recognize in this project, then enter the client ID and any required secret. Click **Done** to return to OAuth settings.
- **Choose** lists the matching clients when the project has several. Find the client by name, check the ID and click **Use**.
- **Edit** lets you change the client shown. This works even if the service accepts Roundhouse directly. To supply a different registration, click **Enter client details**.

The project saves one client for each combination of issuer and client ID. If Drive and Gmail share a Google client, you’ll see it once when you add Calendar. Check the ID and choose permissions for Calendar. **Use client and sign in** opens your browser for Calendar. You can choose a different account.

### If several clients match

**Choose** shows each client for this issuer in the project once. For example, Calendar might offer two Google clients called Office and Archive. Point to a shortened ID to see the full value. Roundhouse leaves the choice to you.

Two Slack servers at the same URL can use different clients. They can also share one client and sign in to different workspaces. Choosing a client identifies the app. You choose the account and approve access in the browser.

When you edit a server, its current client stays selected. Click **Edit** beside the client to see the other matches. Only a successful sign-in saves a new client or switches this server to another one.

## Choose permissions

Each permission has a name the service uses, called a scope. New servers start with all the listed permissions selected, including any write access. Signing in again starts with the previous grant and any newly required permissions.

Click **Choose** or **Edit** beside the server’s permissions, tick the ones you want and click **Done**. Search a long list by name or scope. For example, search for `users:read` in Slack to find the two permissions for reading profiles and email addresses.

Click **Select all** to restore the full list. During a search, **Select all results** selects just the matches. **Clear all** and **Clear results** apply to the same sets. The count includes selections outside the search.

- Permissions required for the current request stay selected even when you clear the list. You can cancel to go back.
- If the server lists several permissions without saying which it needs, choose at least one. Some tools may need more permissions later.
- If the server lists none, you can use the service’s defaults. Use **Add a scope** for a permission the service documents but leaves out of the list.

If sign-in fails, [check the reason and try again](find-an-mcp-server.md#if-the-service-refuses-access). Roundhouse keeps your choices while you change the client or permissions.

## Change an existing connection

Edit the server and open **OAuth settings**. Change the client or permissions and click **Sign in again**. This changes just this connection. To revoke access you’ve already granted, check the service’s own settings.

## Manage saved clients

In the project’s **MCP servers** settings, click **OAuth clients**. Choose a provider, then click **Edit** beside a client. For example, choose **Google** to see Office and Archive. The list shows how many servers use each client. In the editor, you can check the issuer, copy the full client ID and change the name in this project.

Dots under **Client secret** mean the project has a saved secret. To update it, get a new one from the provider. Click **Replace secret** to see how many servers use this client. If you start from **Edit** beside the current client in a server’s OAuth settings, the count covers the other servers. Confirm to replace the secret for every server that uses the client. Each keeps its own permissions.

The service checks the secret when a server next requests a token. If it rejects the credentials or the saved secret is missing, that server shows **Can’t renew access**. Check the client ID and replace the secret. The hub keeps each sign-in and retries automatically. The message clears when renewal succeeds.

**Remove client** stays disabled while the client is in use. Switch each server to a different client or remove the server first.

The hub keeps unused clients and their secrets for reuse in this project. To forget the saved details, click **Remove client** and confirm. The app stays registered with the provider.
