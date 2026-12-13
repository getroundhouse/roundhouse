# Model discovery chooses between a service call and preflight

**Status:** Partly built. A connected ChatGPT plan supports direct discovery. For a machine login, the local provider still needs a checkout and gives the hub a command through `OpenPreflight`.
**First recorded:** 2026-12-12.

Someone installs Roundhouse to try a model released this morning. They should be able to choose it and its effort before their first prompt, even on a fresh hub without a checkout or running worker.

## Two ways to get a catalog

**Model discovery chooses where to ask.** The adapter declares which service can supply a catalog separately from how people sign in. The hub checks the account the chat will use before it looks for a provider. Only a fetch needs credentials.

- **Ask the service directly** for a [connected ChatGPT plan](../reference/codex-cli.md#models-on-a-chatgpt-plan). If the request fails, Retry asks the same service for the same account. Switching sources could show models from another login or a checkout's settings.
- **Use preflight** when discovery needs the CLI. Preflight asks an agent one question through a provider. Other features can use it for their own questions.

Claude and Antigravity use lists shipped with Roundhouse.

## How preflight will run the agent

The hub asks a provider for a fresh instance. The local provider starts a process on the hub's machine. Microsandbox starts a VM. The worker can ask in an empty folder without a project's base image, checkout or setup script.

```mermaid
sequenceDiagram
    participant P as Provider
    participant H as Hub
    participant W as Worker
    participant A as Agent CLI
    H->>P: Create an instance
    H->>P: Start worker with ticket
    W->>H: Connect with ticket
    H->>W: Question and login
    W->>A: List models and efforts
    A-->>W: Catalog or error
    W-->>H: Answer or error
    H->>P: Destroy the instance
```

The [worker dials the hub](workers-dial-the-hub.md) and receives the [account's login](hub-holds-agent-logins.md) directly. The provider destroys the instance as soon as the lookup ends, including on failure, timeout or cancellation.

## When to ask again

The hub keeps the catalog as an [observation](../principles/observations.md) with the time it read it. A service catalog belongs to the agent, service and account. Projects and providers share it. CLI answers also depend on the project, repository, provider and CLI version when known. Even a freshly started CLI can return a cached list.

If a refresh fails, the hub keeps the last answer. The next request can try again after a minute. Each failure doubles the delay up to an hour. A successful answer resets it. The [guide](../guide/reference/chats/models-and-plan-mode.md#choose-the-agent) covers Retry.

## What only the workspace can tell us

A [Codex checkout can replace the catalog](../reference/codex-cli.md#where-codex-lists-models). Ask the workspace's worker about its effective permissions, skills and connected tools. An agent can refuse a listed model or accept one its list omits. If it refuses a choice, keep the draft and ask the person to choose again.

## Chosen over

- **Routing service calls through preflight.** The caller knows what makes an answer complete. For instance, the picker needs supported efforts as well as model names.
- **Requiring every hub to run every agent.** Even listing models writes files. [Claude can start configured MCP servers](../reference/claude-cli.md#listing-models-before-a-prompt). The provider determines where that work runs and how it's isolated.
- **Keeping a preflight machine warm.** It adds a machine to maintain between lookups. Faster instance starts help every workspace.
- **Borrowing a running workspace's worker.** Matching logins, versions and settings adds complexity, risks disturbing active work and leaves the first lookup unsolved.
