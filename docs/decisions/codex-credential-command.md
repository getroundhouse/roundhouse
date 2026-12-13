# Codex asks its worker for an access token and calls OpenAI directly

**Status:** Decided. Not built.
**First recorded:** 2026-12-12.

Two Codex chats on the same Mac can use different accounts without changing the login a terminal uses. A chat in a fresh VM can use the same account as one on the Mac. The person connects each account to the hub once.

For a hub account, the Codex adapter sets a credential command for that launch. The command asks the worker for a short-lived access token for the selected account. Codex makes its model requests directly to OpenAI. Only the hub holds the refresh token. If several workers need a new token at once, the hub renews the session once for all of them.

For Codex, this changes [how the hub holds agent logins](hub-holds-agent-logins.md). The desktop app opens the browser on the machine where the person is signing in. The hub keeps the resulting session and renews it. A launch without a hub account keeps using the machine's login.

## Chosen over

- **Passing the access token in the environment at launch.** A running process can't pick up a replacement that way. In [a trial with a scripted service](../reference/codex-cli.md#changing-credentials-during-a-turn), the credential command let Codex finish a turn across a rejected token without repeating the shell command.
- **Sending model requests through the hub.** That would keep the access token off the worker, at the cost of sending every model request and response through the hub.
- **Running Codex on the hub and commands in the workspace.** This could keep image generation on the machine's login. In [a trial with separate filesystems](../reference/codex-cli.md#which-login-can-make-images), Codex saved the result where the workspace couldn't read it. Roundhouse would have to copy images back and recover the connection to the executor if it broke.

## What it costs

Code on the worker could use the access token until it expires. A worker needs the hub to replace it.

With a hub account, Codex can look at images on models that accept them but can't generate them. That [limit on plan use](../reference/codex-cli.md#sign-in-with-chatgpt) also applies through a proxy. Roundhouse won't switch to the machine's login or bill a separate API account to make an image. Chats using the machine's login keep its tools.

The scripted trials leave open whether a real account can use Roundhouse tools, resume a chat and finish a long turn across renewal.
