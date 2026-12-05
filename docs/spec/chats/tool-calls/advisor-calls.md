# The advisor

The advisor is a stronger model that reads the whole conversation and advises the agent. This is the call the agent makes to ask it.

- **On its line:** `Ask the advisor`, then the first words of the advice.
- **Opened:** all of the advice.
- **Only the advisor:** when the advice is encrypted so that only the agent can read it, the call says that, and doesn't guess at the advice. When the agent carries on without waiting for the reply, the line says `No reply`, and the call stays in the chat, because the agent did make it.

  **The advisor: opened to a reply only the agent can read, then a call the agent went on without, the call it made again, closed on a reply that can be read, and a call that failed.** *Unconfirmed.*

  ![Asking the advisor, opened](../../screens/tool-advisor.png)
