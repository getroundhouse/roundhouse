# The hub runs every provider's program itself, and each provider reaches its machines its own way

**Status:** Decided.
**First recorded:** 2026-11-22, in #2487.

The hub talks to a provider only through the provider protocol, to a program it runs as its own child process, as [providers-over-stdio.md](providers-over-stdio.md) says. No provider connects to the hub from another machine, and the hub never reaches a provider's machines itself. Where the machines are, and how the provider reaches them, is the provider's business. For example, a Vercel Sandbox provider calls Vercel's API. A microsandbox provider runs VMs on the hub's machine through microsandbox's library. To run VMs on another Mac, a provider could call an API served on that Mac, or run `msb` there over SSH, and the hub works the same either way. Several entries in `providers.json` can run one provider with different settings, such as one entry for each Mac.

Workers on those machines don't go through the provider, since every worker dials its hub, as [workers-dial-the-hub.md](workers-dial-the-hub.md) says. So a provider on the hub's machine never has to carry a stream to the machines it makes.

## Chosen over

- **A provider on another machine that dials the hub, as a worker does.** It would add a second way into the hub that has to be authenticated, versioned and reconnected. A provider on the hub's machine can do the same through an API or SSH.
- **A provider protocol that describes machines, which the hub then reaches itself.** The hub would need to know every kind of machine and how to reach it, which is what providers keep out of the hub.
