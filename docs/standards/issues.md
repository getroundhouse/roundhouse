# Issues

When an issue is filed and when it closes, and how it's written, labelled, scheduled and linked to others. `docs/standards/documentation.md` says what goes in an issue rather than a doc, and `docs/standards/writing.md` how any text is worded.

## When to file

An issue is work someone would choose to schedule, or a decision someone has to make, so the open issues are mostly what the product doesn't do yet rather than what a change could have finished. Something a change leaves undone ends in one of three ways, and filing is the last:

- **Finish it,** in the same PR or one stacked on it. That's the default for whatever the change caused or made worse, such as a case it doesn't handle, a test it didn't write, or a doc it left wrong. It's also the default, in a separate PR, for a fix nearby that takes under about an hour, such as a race seen while reading the code.
- **Drop it,** when it isn't worth the time it would take, such as a rename no reader would miss, or a race no test or person has made happen and that would cost little if it did. Say so under **Left open:** in the PR, with why, so the owner can disagree.
- **File it,** when it's a feature someone using the product would notice is missing, a bug a person could hit that's too large to fix in this change, a decision only the owner can make, or work that waits on something outside the repo, such as a dependency's release, which is labelled `needs/upstream`. Work no user sees that's too large to do now is filed only when leaving it costs something specific, such as a test that fails at random or a workaround the next change in that code would copy, and dropped otherwise. Search the open issues first, and add to one that already covers it rather than filing another.

Dropping a feature, or anything an owner doc asks for, is the owner's to decide, as `docs/standards/who-decides.md` says, so an agent files those rather than dropping them.

## When it closes

An issue closes as soon as what it asks is true, and whoever makes it true closes it.

- **Before opening a PR, search the open issues for the files, functions and types it changes,** since an issue names its code, such as `gh issue list --search "SessionSource in:body"`. Name each one it finishes in the PR, as `docs/standards/pull-requests.md` says, so merging closes it. A finished issue left open looks like work, and the next agent repeats it or works around it.
- **A PR that does only part of an issue rewrites the issue's description to say what's left,** as "The description" below says, and the PR that does the last part closes it.
- **A plan closes with its last part.** The PR that closes the last sub-issue, or ticks the last box of its checklist, closes the plan too, and a stack that does everything its issue asks closes that issue in its top PR.
- **An issue found done, overtaken by another change, or a duplicate is closed when it's found,** by whoever finds it, with a comment naming the commit or the issue that settled it.

## The description

- **It's written for whoever builds it next,** so it holds what happens, why, what to build, and what's still open. Leave out how it was found, and the counts and dates behind each claim. Evidence worth keeping goes in a comment, as "Comments" below says.
- **Once something is decided, rewrite the description around it,** and take out the options that weren't chosen. Paragraphs added below leave the reader to work out which still holds. A question is the exception, since its options are what it's about: the answer goes at the top, and the options stay.
- **Before filing, read it once as that reader, and cut whatever wouldn't change what they do.** One that runs past about 500 words is usually holding a plan, so split it into sub-issues, as "What a plan holds" below says.

## Comments

**Most changes to an issue need no comment.** The description says where things stand, and GitHub keeps its earlier versions. Don't comment to say that it changed, that something was decided or that work moved on.

Comment with what someone would look for later and couldn't find in the description, a doc or a PR:

- **Evidence,** such as what a trial or a measurement found, or how a bug was reproduced. Write one comment when the work is done, and edit it if a later run changes the result.
- **Why something was decided,** when neither a decision record nor a PR will say. Write one comment once the decisions are settled, rather than one for each.
- **Why an issue closed,** when no PR closed it.

**The test:** if the comment weren't there, would the next person do something different, or have to find something out again?

## Each kind's outline

Its parts come in this order. Leave out a part with nothing in it.

**A bug:**

1. What goes wrong and when, as someone who hit it would recognize it, and whether that was seen in the app or predicted from the code.
2. How a person gets there, when it isn't obvious.
3. Why it happens, naming the code.
4. Ways to fix it, when you see any.
5. A decision the owner has to make first, as a question, when there is one.

For example, an issue that opens:

> If a chat's saved effort or model is no longer offered, changing just its approval mode fails, with an error about the effort or the model rather than the mode.
>
> **How a chat ends up like that.** An update stops offering the effort or model a chat was using.
>
> **Why the change fails.** `LiveSession::configure` (`crates/hub/src/session/live.rs`) checks all three of the chat's settings after the change, not just the one being changed. So the effort that was already there fails the check, and the mode change is refused, though the new mode is fine.

**A feature or a task:**

1. What's true once it's done, in one concrete case: what a person sees, or what a caller gets back.
2. What's there already that it builds on, naming the code.
3. What to build, a bold-led bullet for each part.
4. What's still to find out, and a decision the owner has to make first, as a question.
5. When it's done, as something a test or a person could check.

**A question:**

1. What's undecided, and what waits on it.
2. What's known, from the code, a test or a doc.
3. Two to four options, each with what it costs, the recommended one first.

**A plan:** what the work achieves, in a paragraph, then its parts as sub-issues or a checklist, in the order they go, with why when the order isn't obvious.

## Labels and fields

Labels answer five questions, each with its own prefix, so any common search is one filter: what kind of issue it is, which part of the system it's in, who has to move it next, which platform it's on, and what it's a concern for. A new label takes one of these prefixes, or the question it answers becomes a sixth.

**Kind: exactly one.** It says how the issue closes. An issue with no kind hasn't been triaged.

| Label | What it is | It closes when |
|---|---|---|
| `kind/bug` | Something built that behaves wrongly, including under failure | It's fixed, with a test |
| `kind/flake` | A test that sometimes fails with nothing changed, whether the cause is in the test or the product | Its cause is fixed, and repeating the test confirms it, as "A flaky test" in `docs/standards/merging.md` says |
| `kind/feature` | Something a person using the product would notice is missing | It's built |
| `kind/task` | Work no user sees: tooling, docs, setup, refactors, code brought up to a standard | It's done |
| `kind/question` | Something not settled, whether a design or a decision | It's answered, and the outcome is in a doc |
| `kind/plan` | An issue that breaks work into parts, or orders other issues | What it holds is closed |

Something that could go wrong has no kind, since "watched" has no end. In our code it's a bug, seen or predicted, and is fixed, filed or dropped as "When to file" says. Outside it, such as an agent's CLI or a limit of GitHub's, it's `needs/upstream` when there's something to ask for there, or a question when there are options to weigh. One that's accepted closes as not planned, with why, and gets a sentence where the code or a reference doc needs to know.

**Area: one or more.** Areas follow the parts in `docs/reference/layout.md`, such as `area/hub` and `area/transcript`, and small or unbuilt parts share one, such as `area/mobile` for the iOS app and the relay. Each area's description on GitHub says what it covers. Four cover what isn't a part: `area/install` for building, installing and updating the app, `area/dev` for developing Roundhouse itself, `area/docs`, and `area/project` for the license, scope and overall plans. Nothing else becomes an area.

**Needs: at most one,** when someone other than an agent has to move it next. Agents leave these alone until that happens.

- **`needs/owner`:** only the owner can move it, because it needs their decision, their account or device, or their judgment by hand. A PR that changes an owner doc or a file that enforces a standard, or holds a choice for the owner to confirm, gets it too, and waits for the owner's approval.
- **`needs/upstream`:** it waits on a project this repo doesn't own, such as a change of ours to offer gpui-kit or Zed, or a release of an agent's CLI. The issue says where it stands there, such as the link to the pull request it was offered in.

**Platform: each it happens on, when that's not all of them.** `platform/macos`, `platform/windows`, `platform/linux` and `platform/ios`. An area says which code an issue is in and a platform which system it shows on, so a bug in the iPhone app is `area/mobile` and `platform/ios`, and a bug in `client-core` seen only on Windows is `area/client-core` and `platform/windows`. A platform gets its label once something of ours runs there.

**Concern: when it cuts across areas.** `concern/security`, for anything that would let someone else read what's yours or act as you. A concern is added when there's a search someone would run for it, not ahead of one.

Everything else uses GitHub's own fields rather than a label:

- **When:** a milestone. An issue with no milestone is in the backlog, and there are no priority labels.
- **What a plan holds:** a plan that breaks one piece of work into parts uses sub-issues, which nest and show progress. A plan that orders or selects issues with their own reasons to exist uses a checklist, since an issue can be in several.
- **Blocked:** one issue waiting on another, without being part of it, is a "blocked by" link.
- **Duplicate, or won't do:** the reason it was closed.
