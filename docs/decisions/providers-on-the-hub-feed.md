# Clients learn about providers through the hub feed

**Status:** Decided, and built.
**First recorded:** 2026-12-12.

Add project warns when a folder has no remote address and a provider uses a separate filesystem. A provider can finish connecting while the dialog is open. The warning should appear then, and a slow provider should never delay the others.

The [hub subscription](one-way-to-subscribe.md) lists every configured provider, then sends changes. The hub owns the name, which provider is the default and how its connection to each provider stands. A successful connection tells us the provider answered. Starting an instance can still fail.

The capabilities and worker environment come from the same handshake. The hub keeps them together as one [observation](../principles/what-the-hub-keeps.md) per provider. Before the first answer they're unknown. On disconnect the last answer still tells the dialog which folders need an address. A new hub reads the configuration again, since a name can now refer to a different provider.

## Chosen over

- **Asking when the dialog opens.** Each client would have to decide when to ask again and could miss a change while the dialog stays open.
- **Offering a list request alongside the feed.** Both would carry the same information. Even a command that reads it once can take the initial list from the hub subscription.
