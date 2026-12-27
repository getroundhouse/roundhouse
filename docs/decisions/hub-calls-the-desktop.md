# The hub calls the desktop over the connection the desktop opened

**Status** Built.
**Decided** 2026-12-26.

A chat can use several computers while its worker stays in the workspace. Each [desktop dials the hub](clients-dial-the-hub.md). The hub can call back over that authenticated connection when the desktop advertises support and [allows requests from that hub](computer-access-trust.md).

The receiving desktop runs commands as the logged-in user. A phone can approve a command without receiving a call to run it. Hosting a hub alone gives a workspace no new access to the host.

## Chosen over

**Have desktops subscribe to offers and claim work.** The hub would have to track claims and settle what happens when the desktop disconnects during a claim. The worker protocol already lets both ends make calls over one connection.

## What it costs

The client protocol needs calls in both directions. The hub must keep serving clients that know only how to call the hub.
