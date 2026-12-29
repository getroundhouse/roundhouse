# An app subscribes to what each view needs kept current

**Status:** Decided. Partly built: Client 7 works this way. The older JSON feed still serves fixed levels to whatever hasn't moved.
**First recorded:** 2026-12-28. Replaces [one-way-to-subscribe.md](one-way-to-subscribe.md).

Declare a subscription for the facts a view needs together. It can mix history, records, observations and live output. A chat's records include proposals, which the hub owns, and context usage, which the agent reports.

A view can be as small as a chip. A GitHub link in a loaded transcript row needs its status refreshed only while the chip is in sight. Two chips for the same pull request [share one subscription](../../crates/client-core/src/client/chips/held.rs). With rRPC, [`rrpc-views`](../../crates/rrpc/README.md#shared-views) shares identical reads within a client session.

Fixed levels were chosen when every subscription needed separate rules for starting, being replaced and recovering. One kind of subscription meant writing those rules once. rRPC now [recovers every `State` and `Live` subscription](../../crates/rrpc/README.md#recovery) the same way, so a new subscription no longer adds any.

## What the hub keeps current

The hub knows when a project is renamed. To learn that a pull request merged, it has to check GitHub. The open subscriptions tell it which pull requests to check. A separate report of what's on screen could fall out of sync with those subscriptions.

Inside the hub, [`Followers`](../../crates/hub/src/hub/followers/list.rs) counts subscriptions to each subject it tracks across clients and protocols. If a desktop and a phone both show the same pull request, the [hub checks GitHub](../../crates/hub/src/hub/github_reads/followed.rs) once for both. It keeps checking until [the last subscription closes](../../crates/hub/src/hub/followers/tests.rs).

## Chosen over

- **A few fixed levels.** An app is sent everything at a level, even what no screen shows. The app then has to pick out and combine what a view needs.
- **One subscription for all visible chips.** Scrolling one chip out of sight would replace the whole subscription or require a way to change its inputs. Individual subscriptions let the app keep the others open.
- **Subscriptions an app composes from conditions.** The hub would run a query for each app on every change. A view declared in the protocol can still take a parameter, such as the part of a chat on screen.

## What it costs

- A screen that needs something new can need a protocol change.
- Two subscriptions can carry the same fact, so two views can briefly disagree.
- The hub can send a cached reading even if the subscription forgot to register with `Followers`. The first value can look right and then go stale.
