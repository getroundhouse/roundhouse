# Pull requests

Write for the owner deciding whether to merge and the engineer who finds the commit through `git blame`. Both need to know what changed and why.

## Title

Start with a verb. Say what's true now, in the user's terms for a visible change. For a fix, name what works again, such as "Stop setup even when Stop comes before its script has started".

Use sentence case and the interface's exact labels. Keep the title within 70 characters so GitHub shows it in full. Omit prefixes, issue numbers and the final full stop.

## Description

Describe the PR as it stands. Rewrite it when it changes. A small change needs only a few short paragraphs.

Keep this order and the last four labels exactly as shown so the owner can scan them. Omit empty parts except **Checked:**.

1. **Place in the stack.** Open with the PR's position and what the stack does.
2. **What was wrong or missing, and what's true now.** Give it a paragraph or two, starting with what a user would notice. Put anything that needs the owner's judgment here. Name every issue finished with `Closes #N` or, for a bug, `Fixes #N`. Use `Part of #N` for partial work.
3. **How it works, and why.** Give each part a paragraph or bullet with a bold lead. Give each choice a reviewer might question a separate paragraph. When adding or moving state, start one with **Where the state lives:** and say who owns it and why, per `docs/principles/state.md`. Name files where helpful.
4. **What changes on screen.** Link the gallery image at the PR's commit so it survives branch deletion (`https://github.com/getroundhouse/roundhouse/blob/<commit>/docs/spec/screens/<screen>.png?raw=true`). Attach an app screenshot for anything the gallery misses. Describe each image in its alt text.
5. **Needs the owner:** Describe each change to an owner doc or a file enforcing a standard, and each product choice to confirm. Identify anything *Unconfirmed* and anything already approved in conversation. Use the `needs/owner` label exactly when this part appears. Other labels and milestones belong on issues.
6. **Checked:** Give each check and result a line or two. Separate local checks from work left to CI. Say why if no local checks applied.
   - For a changed concept or workflow, name the guide pages you updated or say why none needed changes.
   - Say what each changed test covers. For a new test, say why the case didn't fit an existing test.
   - If you deliberately broke the behavior to check a test, say what you changed and what the test showed.
   - For manual checks, give the machine, OS, action and result.
   - For a requested review, name the lanes and the findings that changed the PR. Say whether fixes were checked, which must fixes you answered without a change and which bugs you passed on, filed or dropped. Describe fixes in part 3. Report a whole stack's review in its top PR.
7. **Not checked:** Say what remains unverified and why.
8. **Left open:** For each omission a reader might notice, link the issue or say why you dropped it. Finish problems this change caused here or in a PR stacked above it, as `docs/standards/issues.md` requires.

Put code, files, commands and test names in backticks. Omit plans beyond **Left open:** and numbers nobody will act on, such as test counts. PRs and commits are public, so keep private matters out as `docs/standards/documentation.md` requires.

## The commit

GitHub squashes the PR into one commit on `main` with the PR's title. Condense parts 2 and 3 into a few plain text paragraphs without Markdown, wrapped at 72 columns. End with `Closes #N` or `Fixes #N` when the PR does.
