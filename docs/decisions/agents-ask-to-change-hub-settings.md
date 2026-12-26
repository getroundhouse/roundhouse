# Agents ask to change hub settings as they do project settings

**Status:** Decided. Not built.
**First recorded:** 2026-12-26.

An agent setting up [AWS access](aws-trusts-the-hub.md) needs the hub's public address turned on first. It asks with `configure_hub`, as it asks to [change its project](approval-for-project-changes.md) with `configure_project`, which `update_project` is renamed to. The hub holds each change until a person approves it. `get_hub` and `get_project` read the settings with no approval.

**Each call changes one setting.** It gives the revision the agent read and a reason. The card asks one question and explains one effect. The call returns once the change has taken effect, or says why it couldn't.

**An agent can ask only for the settings a tool names.** The hub's first is its public address. Two kinds are never added:

- **A setting that lets agents do more without asking,** such as **Skip Claude's safety checks**. An agent can't ask for fewer checks on itself.
- **A setting that takes a secret,** such as a connected account. The secret would stay in the chat.

## Chosen over

- **`update_hub` and `update_project`.** Tools such as `change_chat` need no approval, and "update" and "change" mean nearly the same. "Configure" says it's for settings.
- **Turning on the address as part of saving a project's role.** AWS setup would need one approval instead of two. Other features will need the address without a role, and a person may want it by itself.
- **A tool for each setting.** Every agent would load the definitions of all of them.
- **Several settings in one call.** The card would have several effects to explain, and a person couldn't approve only some.
- **Leaving hub settings to people.** The agent would have to stop partway through setup while a person finds the switch.

## What it costs

An agent in any project can ask for a change that affects all of them, so the card says who shares the setting. Each setting added needs a card that explains what approving it does.
