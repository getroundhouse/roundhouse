# Agents ask to change hub settings as they do project settings

**Status:** Implemented.
**First recorded:** 2026-12-26.

An agent setting up [AWS access](aws-trusts-the-hub.md) needs the hub's public address turned on first. It asks with `configure_hub`, as it asks to [change its project](approval-for-project-changes.md) with `configure_project`, which `update_project` is renamed to. The hub holds each change until a person approves it. `get_hub` and `get_project` read the settings with no approval.

**Each call changes one setting.** It gives a reason and the revision of the setting the agent read. The card asks one question and explains one effect. The call returns the settings once the change has taken effect, or says why it couldn't.

**A change replaces only the value the agent read and the person was shown.** The hub checks that value before asking, and again in the transaction that saves the change. A setting's revision is a hash of its value. The project's own revision also moves for a rename or a line of build output, which would refuse a change nothing conflicts with. Asking for the value a setting already has succeeds and asks nobody.

**Every setting goes through the same steps,** in `crates/hub/src/hub/tools/configuring.rs`: check, ask, save, wait for it to take effect. A setting adds its value to the tool and a variant to `SettingsChange`, and the compiler then asks for the parts that differ.

**Every card has the same layout.** It says whose setting it is, why the agent is asking, the new value, what happens on approval and where a person can change it later. A setting fills in its own question, details, value, effect and button. The agent's only words are its reason, under a heading that says so. Text it could put anywhere else might be taken for Roundhouse's.

**An agent can ask only for the settings a tool names.** The hub's first is its public address, which it can ask to have turned on but not off. Two kinds are never added:

- **A setting that lets agents do more without asking,** such as **Skip Claude's safety checks**. An agent can't ask for fewer checks on itself.
- **A setting that takes a secret,** such as a connected account. The secret would stay in the chat.

## Chosen over

- **`update_hub` and `update_project`.** Tools such as `change_chat` need no approval, and "update" and "change" mean nearly the same. "Configure" says it's for settings.
- **Turning on the address as part of saving a project's role.** AWS setup would need one approval instead of two. Other features will need the address without a role, and a person may want it by itself.
- **A tool for each setting.** Every agent would load the definitions of all of them.
- **Several settings in one call.** The card would have several effects to explain, and a person couldn't approve only some.
- **Leaving hub settings to people.** The agent would have to stop partway through setup while a person finds the switch.

## What it costs

An agent in any project can ask for a change that affects all of them, so the card says who shares the setting. Each setting added needs its own words for what approving it does.
