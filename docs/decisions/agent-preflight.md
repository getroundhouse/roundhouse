# Preflight asks the model service directly or starts a worker for one lookup

**Status:** Decided, not built. Today `OpenPreflight` gives the hub a command to run. The local provider needs a checkout to list Codex models. Claude and Antigravity use lists shipped with Roundhouse.
**First recorded:** 2026-12-12.

Someone installs Roundhouse to try a model released this morning. They should see their account's current models and settings before creating their first workspace. They can pick the new model and effort, send the prompt and walk away, without waiting for a Roundhouse update.

Preflight discovers those choices without sending a prompt. It works on a fresh hub with no workspaces, no checkout and no running workers.

## Two ways to get an answer

The agent's adapter knows which questions the model service can answer for the selected account. If the API answers the whole question, the hub asks directly without starting an instance. Model names alone don't tell the picker which efforts each model takes.

```mermaid
flowchart TD
    first[First lookup] --> ask{Can the service answer?}
    refresh[Refresh] --> ask
    ask -->|Yes| api[Ask the model service]
    ask -->|No| worker[Start a worker for this lookup]
    api --> hub[Hub keeps the answer]
    worker --> hub
    hub --> picker[Model and effort picker]
```

When discovery needs the agent's CLI, the hub asks a provider for a fresh instance. The local provider starts a process on the hub's machine. Microsandbox starts a VM. The worker can ask in an empty folder without a project's base image, checkout or setup script.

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

For each question, consider when we can answer it, what it costs to ask and how long we can trust the answer.

The hub keeps the catalog as an [observation](../principles/observations.md) with the time it read it. Even a freshly started CLI can return a cached list. Projects can share a catalog when the account, agent, CLI version and relevant settings match. We expect Roundhouse to supply the same CLI version for discovery and launch. A local override can break that match.

We accept the cost of an occasional instance. To spare someone the wait, the hub can refresh when an account connects, after a CLI update or on a schedule. A person can also refresh on demand and retry a failed lookup.

## What only the workspace can tell us

A [Codex checkout can replace the catalog](../reference/codex-cli.md#where-codex-lists-models). Ask the workspace's worker about its effective permissions, skills and connected tools. An agent can refuse a listed model or accept one its list omits. If it refuses a choice, keep the draft and ask the person to choose again.

## Chosen over

- **Requiring every hub to run every agent.** Even listing models writes files. [Claude can start configured MCP servers](../reference/claude-cli.md#listing-models-before-a-prompt). The provider determines where that work runs and how it's isolated.
- **Keeping a preflight machine warm.** It adds a machine to maintain between lookups. Faster instance starts help every workspace.
- **Borrowing a running workspace's worker.** Matching logins, versions and settings adds complexity, risks disturbing active work and leaves the first lookup unsolved.
