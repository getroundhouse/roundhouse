# Use your ChatGPT plan with Codex

Connect ChatGPT once on a hub to use your plan in Codex chats, including in a fresh workspace on another machine. Your terminal keeps its usual Codex login.

## Connect an account

In the desktop app, open **Settings**, then **Agents** on the hub you want. Click **Connect account** and choose **Codex**.

![The ChatGPT sign-in panel under Added in Agents](../../spec/screens/plan-connect.png)

1. Click **Continue with ChatGPT**.
2. In your browser, choose your ChatGPT account and workspace. Allow Roundhouse to use your plan.
3. Return to Roundhouse, check the account and click **Got it**.

The first Codex account you connect becomes the default for new Codex chats. To use another, choose it in **Default accounts**. Each chat keeps its account until you move it. Codex won't switch accounts automatically when one reaches a limit.

## Check usage or sign in again

In a chat, rest the pointer on the context ring beside Send. **Manage usage** opens [ChatGPT settings](https://chatgpt.com/settings/usage). Your plan or credits cover eligible requests. This sign-in doesn't include image generation or hosted connectors. Codex can still use local tools and the hub's tool servers.

![The account and Manage usage on the context card](../../spec/screens/plan-usage.png)

The hub keeps your sign-in and renews access as you work. If ChatGPT asks you to sign in again, open the account’s **…** menu in **Agents**. Choose **Renew**, or **Connect again** if the hub has already disconnected it. Choose the same account and workspace to keep its chats.

**Disconnect** ends the hub's access to that account. A worker may still have an access token until it expires. Reconnect the account or move its chats to keep working.
