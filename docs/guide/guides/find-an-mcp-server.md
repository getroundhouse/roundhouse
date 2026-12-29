# Find an MCP server

Choose a service by name or paste a server URL. You add one server at a time to a project.

1. In **Settings**, choose a project under **Projects**. Open **MCP servers** and click **Add server**.
2. Find the server by name or URL.
   - Search by service name or host, then click a service to open its setup. For example, type `drive` and click **Google Drive**. **Back** returns to your search.
   - Paste a URL into the same field. If it matches a catalog URL exactly, click the service that appears. Otherwise, enter a name below the URL. Roundhouse keeps any extra path or query in the address. Clear the field to browse again.
3. Check the name and URL. Searching the catalog and typing a URL stay on your device.
4. Click **Sign in**. Your browser opens directly if the service recognizes Roundhouse or lets it register automatically. For services such as Google Drive that need a client you registered, [choose the client and permissions](use-an-oauth-client.md) first.
5. Check the account and access the service requests. After you approve, close the tab and return to Roundhouse. Look for **Signed in** beside the server.

![Search services or paste a URL in the MCP server catalog](../../spec/screens/mcp-catalog.png)

## Choose how much access to request

> [!NOTE]
> The permission controls need a desktop app and hub connected over Client 7. If **OAuth settings** is missing, update both.

For a new connection, Roundhouse selects all the permissions the MCP server lists, including any write access. It also includes any other permissions the server requires. If the server names none, the service chooses its defaults.

Open **OAuth settings** before signing in to change the selection or use a different client. For example, Artificial Analysis lists four permissions. You can keep just `language:read` if you only want language benchmarks.

When you sign in again, Roundhouse starts with the permissions you previously granted and adds any the server now requires.

## If the service refuses access

Check the message in your browser. Some services show the reason only there. If the server row still says **Waiting for approval**, click it to reopen the page.

If the service sent a refusal, click the warning in the server row to see what happened. To change your entries, open the row’s **…** menu and choose **Back to setup**. Your choices are still there.

- If the service rejects the permissions you requested, choose **Edit permissions**. Clear any optional permissions the service won’t allow. Click **Done**, then sign in again.
- If you see **Review settings**, check the client and permissions before trying again.
- If the service declines without saying why, check the account in your browser when you try again.
- If you see a service’s own error code, such as Google’s `admin_policy_enforced`, look it up in the service’s documentation. If your organization blocks the app or a required permission, give the code to your administrator when you ask for access.

A failed attempt leaves any existing connection in place.

## Change the server details

Choose **Edit** to rename a service from the catalog, change its URL or [connect with a key or without credentials](add-a-project-mcp-server.md#connect-a-server). For a custom URL, you can enter the name and choose how to connect right away.

To add another service or account, click **Add server** again. If the catalog name is taken, Roundhouse suggests an available name such as **Drive 2**. Keep it or type a name that tells the accounts apart, such as **Drive Personal**.
