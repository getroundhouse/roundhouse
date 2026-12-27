# The desktop trusts each hub it enables to check approvals

**Status** Built.
**Decided** 2026-12-26.

Only someone at the receiving computer can enable a hub in Computer access. The desktop checks that choice before starting a command. Turning a hub off and back on requires fresh approvals for that computer.

Anyone connected to the hub can answer a request. The hub takes the first person's answer and keeps the permissions for each chat and computer. An agent can ask even in Full access, but can never approve its request.

Each permission names the receiving [device by its key](device-is-its-key.md). **Run once** covers the exact command and starting folder shown. **Allow all in this chat** covers any command that chat requests on the same computer until the chat closes or someone revokes access.

## Chosen over

**Have the receiving computer verify approval from the answering device.** Each computer would need to know which other devices could approve and when they lost that right. The [hub already admits devices](clients-dial-the-hub.md) and gives them the same rights.

## What it costs

A compromised hub could claim a person approved a command and run it as the logged-in user on a computer that has enabled that hub.
