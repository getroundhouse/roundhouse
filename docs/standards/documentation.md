# Documentation

Where each kind of information goes. There are two places: markdown in this repo, for what stays true, and GitHub, for what changes. Docs say how things are, and GitHub tracks what's changing. A few kinds of information go in neither, and are kept private instead.

**The test:** would it still be true if nobody changed the code or the design? Then it goes in a doc. If it can be finished, closed or go out of date on its own, it goes on GitHub.

Two things belong in neither place. Why a piece of code is the way it is goes in a comment beside it, as `docs/standards/comments.md` says. Why a change was made and how it was checked go in its commit message and PR, as `docs/standards/pull-requests.md` says.

## Docs

`docs/README.md` lists every doc, by the folder it's in. A folder holds one kind of doc, and says who decides it.

A doc describes how things are. It leaves out what was removed or replaced, and how a change was made or checked, since git and the PR keep that. Each doc has one purpose, and something that fits none of them gets a new doc rather than a section in a nearby one. A purpose is narrow enough when someone doing the task the doc is for needs all of it. Each doc also has a word limit, and each table cell another, which a test in `tools/policy` holds them to. So adding to a full doc means taking a whole point out, moving one to the doc it belongs in, or splitting the doc. It never means shortening sentences to fit, since a doc that says as much in fewer words isn't shorter to read, only harder. A doc that was longer when the limits came keeps a higher ceiling, which only comes down. The design system's tables in `docs/spec/components.md` have no limit until the design's process says what they become. The guide has no limit, which is *Not built*.

The guide (`docs/guide/`) is the product doc, owned by the owner and written for someone using Roundhouse. It explains what the product does and how to use it at a user's level, not rule by rule. Most PRs don't touch the guide; only a change that alters a user's workflow, mental model or lookup table updates it. `docs/guide/reference/` holds lookup tables such as keys, the command line, configuration and data locations, never screen-by-screen behaviour.

`AGENTS.md` is read at the start of every session, so it stays lean: it holds what every task needs, and points to the docs for the rest.

## Where a sentence goes

Ask these in order, and stop at the first yes:

| Question | It goes in | Decided by |
|---|---|---|
| Does a person using Roundhouse need to know this concept, workflow or lookup? | The guide, in `docs/guide/` | Owner |
| Does the same rule recur across features, including technical or performance guarantees? | A principle, in `docs/principles/` | Owner |
| Is it a consequential choice—costly to reverse, shaping features or architecture, or settled after weighing real alternatives? | A decision record, in `docs/decisions/` | Owner |
| Is it a fact about a system this project doesn't own, or how to work here? | A reference doc, in `docs/reference/` | Agents |
| Is it detailed product behaviour, a threshold, a label or an edge case? | The test that holds it (or a gallery screen for how it looks) | Agents write; owner reviews in PR |
| Is it upcoming work, or pre-build alignment on what to build next? | A GitHub issue, a proposal or a design board | Owner |
| Is it why a change was made at the time? | The commit message and PR description | Whoever makes the change |
| None of those | The code, with a comment where the reason isn't plain from it | Agents |

Three things the questions leave open:

- **The guide stays high-level.** Put something in `docs/guide/` when a user would be confused, surprised or burned without knowing it. Detailed behaviour, edge cases and internal thresholds belong in tests, not in prose.
- **Pre-build specs close when the work ships.** Align on upcoming behaviour and design in an issue, a proposal or `design/`. Once shipped, update the guide if a user's workflow changed, lock behaviour in tests, put local reasoning in the commit message, and close the issue.
- **A fact about an outside system gets a reference doc when more than one place depends on it, or when it took an experiment to find.** Otherwise it's a comment at the one place that depends on it.

So no doc describes how a part works, and no doc enumerates every behaviour screen by screen. The code and its tests say that, and git history (`git log -L`, `git blame`) holds local reasoning. A doc holds what the code can't say: what the product is for a user, what the system is built to obey, consequential choices and their alternatives, and what an outside system does.

A decision record is written once, with its date, and only its status changes afterwards. When the choice changes, a new record replaces it and the old one says which.

## GitHub

| Information | What it holds | Where |
|---|---|---|
| Work | What to build, fix or do | Issues |
| Questions and decisions | Anything not settled yet, and the discussion that settles it | Issues |
| Risks | What could go wrong | Issues, as bugs or questions |
| Plans | What comes next, in what order, and why | Milestones, and issues that order other issues |
| Status | What's left to do | Issue descriptions |
| Results | What a run, measurement or review found | Issue comments and PRs |

What a change leaves undone is finished, dropped with a reason, or filed, as "When to file" in `docs/standards/issues.md` says. What's filed is an issue, even when a chat or a PR mentions it. A local agent review files nothing: it reports its findings to whoever asked for it, and they decide.

An issue's description says where things stand, and changes when they do. Its comments hold the few things "Comments" in `docs/standards/issues.md` lists. Each one says what it holds, not where it came from.

## Kept private

The product's name and trademarks, its domains and accounts, and other legal or business matters go in the private repo, `getroundhouse/private`, and nowhere in this one: not in a doc, an issue, a PR or a commit message. This repo is public, and so are its history, issues and PRs. Research into other companies' names and marks shouldn't be, and neither should plans that would tip someone off before a name is held. What's already public is the exception: the marketing site's address, `https://getroundhouse.dev`, is on the repo's About box and linked from the README, so a doc, an issue or a PR can name it. The ID of the Apple Developer team that signs releases is public too, since every release's signature shows it: the script that installs a hub names it, to check a Mac's download, and it's written nowhere else. A domain nobody has been shown stays private, and so does how any domain or account is held. The private repo's issues follow the same rules as this repo's. Work here mentions such a matter only as far as the code needs, such as the rename itself.

## Where they meet

1. **Nothing lives only in a chat or an agent's memory.** Whatever a conversation settles goes in a doc or an issue, as part of the same work.
2. **A decision moves when it's made.** It's discussed in an issue. When the issue closes, its outcome and a short reason go where the table above puts them, in the same PR. A decision record or the PR says what it was chosen over. An issue that asked the question keeps its options.
3. **The reason stays with the design.** A doc says why things are as they are, in a sentence or two. The evidence behind it stays in the issue, or in git.
4. **A bug's lesson goes where it'll be seen:** a comment at the fix, or a rule in a standard. The story stays in its issue and PR.
5. **Issues link to docs, and docs don't link to issues.** An issue closes, and a doc that pointed at it goes stale. A doc can link to a decision record, which doesn't change. When a doc or section that an issue links to moves or goes, the same change fixes the issue.
6. **Targets go in docs, and results on GitHub.** "A frame in under 8 ms" is a standard, and "6 ms on a given day" is a result.
7. **A doc can describe design that isn't built, but not progress toward it.** An agreed part that doesn't exist yet is marked once as not built, and where the code does something simpler for now, the doc says what. What's left, and in what order, is on GitHub.

In a doc, these usually mean a sentence belongs on GitHub: a date, a count of runs, "yet", "so far", "still", "next step", who decided something and when, or an issue or milestone number. A decision record is the exception: it carries its date and the PR that made it. A version is fine where it says what a fact is about, such as which CLI release behaved that way.

