# Writing

**Assume the reader is as capable as you are and has less context.** Another agent can work out routine steps. Give it the goal, the constraints and the reasons for decisions it can't infer from the code.

Write for an engineer who knows Roundhouse and its platforms but hasn't read the code in question. For the user guide, see `tools/guide/README.md`.

## What to say

- **Lead with what the user sees or the caller gets back.** Explain the code afterwards. If the reader needs to decide something, put that decision first.
- **Say what the reader will act on, then stop.** Give the test and its result. Say what's uncertain. Shorten a document by cutting whole points.
- **Use an example only when it resolves an ambiguity.**
- **Give titles the words someone would search for.** Say what goes wrong or what's true afterwards.

## Wording

- **Use names and standard technical terms.** Follow `docs/reference/terms.md`. Spell identifiers exactly and put them in backticks. Name the members of a group. Introduce unfamiliar terms the first time they matter.
- **Give each sentence one idea.** Keep the nouns. Attach at most two clauses to the main clause. In docs, keep sentences within 40 words. Put details after a bold lead.
- **Name what's owned.** "The machine's own" leaves the reader guessing. Say "the machine's login". Never write "of its own" or the equivalent with another possessive. Say whether something is separate, who owns it or whether it exists.

## Editing

Read the relevant code first. Apply these rules to the passage you touch, even if the surrounding text differs. Correct errors and mention them in the PR. Leave a passage alone if you can't establish its meaning.
