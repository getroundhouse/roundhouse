# The spec says what a person experiences, and its detail is in tests

**Status:** Decided, and built for the docs and the spec's page. Rewriting each area of the spec waits on #3270.
**First recorded:** 2026-12-04, in #3270.

The spec says what a person experiences of each feature: what they see, what they do and what they can count on, at the level you'd brief a director of product on to approve it. How a rule is carried out, in values, words on screen and single cases, is detail, held by the test that names the rule. A technical guarantee, such as a hub leaving a database it refuses untouched, is a principle or a decision record, however much it matters. Where a person would notice it, the spec says what they'd notice. A picture is detail too: a file shows up to three, and each of the rest names its rule in the gallery.

Who decided a sentence doesn't change where it goes. A rule an agent writes waits for the owner's approval in its PR, so nothing merged into the spec is unconfirmed. A test that holds a detail an agent chose links to its rule with `unconfirmed`:

```rust
#[spec("chats.md", "a-command-s-title-is-what-the-agent-said-it-s-doing", unconfirmed)]
#[test]
fn a_command_with_no_description_says_it_runs_something() {
```

The owner confirms each choice in its PR. `cargo run -p spec-page` lists each rule's tests under it, marking the unconfirmed ones, so one merged unconfirmed is confirmed with its feature. A file that runs long is split where a part could be approved or dropped by itself, into files in a folder named for it, and only then cut.

By 2026-12-04 the spec had about 121,000 words and 1,150 *Unconfirmed* marks, too long to read or confirm. Most of it was detail that tests already held.

## Chosen over

- **The spec holding what the owner decided, and tests holding what agents chose.** Who decided says how settled something is, not what kind of thing it is: the owner decides details, and an agent can choose a rule.
- **A rule being whatever a person relies on, or would be hurt by losing.** That pulled technical guarantees, such as never running a hub as root unasked, into the spec, where the principles and decision records already held them.
- **Keeping each agent's choice in a list at the end of its feature's file.** Nothing checks it against the code, and it grows with every PR.
- **Only the PR,** for a detail. A choice nobody reviewed is lost once the PR merges.
- **Rules marked *Unconfirmed* in the spec.** Anything merged into a spec short enough to read is something the owner should have seen and decided.
- **A limit on a file's words alone,** of 500. It was met by shortening sentences until they were hard to read, with as much said.
- **Changing one area at a time.** The rest would keep growing.

## What it costs

- **Whether a sentence is a rule or detail is a judgment,** which a limit of 10 rules on each file forces. Its 700 words, not counting screens and their captions, leave room to say each rule in whole sentences.
- **`look.md` and `components.md` aren't covered.** They're the design system's tables, which `look`'s tests read, and what they become waits on the design's process.
- **A detail no test holds needs a test written before it leaves the spec,** or it's lost.
- **Some rules can't be linked to a test,** such as one about a permission only a person can give. They say how they're checked, as `docs/standards/manual-checks.md` does.
