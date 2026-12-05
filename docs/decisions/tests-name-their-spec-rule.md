# A test names the spec rule it holds

**Status:** Decided, and built for the tests linked so far. Linking the rest waits on #3270.
**First recorded:** 2026-12-04, in #3270.

A test that holds a rule of the spec says which, with an attribute from `spec-link`:

```rust
#[spec("chats.md", "a-command-s-title-is-what-the-agent-said-it-s-doing")]
#[test]
fn the_title_is_what_the_agent_said_it_is_doing() {
```

The rule is named by its words in bold, as a slug, the way a heading gets an anchor. The attribute reads the file as the test is built, with `spec-index`, which the spec's page reads it with too. When no rule has those words, the build fails, and the error names the nearest rule, which is usually the same rule reworded. The file is built into the test, so changing it builds the test again, and CI runs the checks for a PR that changes only the spec.

This is what lets the spec hold the product's decisions while the tests hold the detail, as #3270 plans, where most of the detail is in tests already. A link keeps the two from drifting: a rule can't be removed or reworded without the tests that held it being named.

It goes the other way too. `tools/policy` refuses a rule no test names, so a rule's detail can't leave the spec with no test to hold it. A rule that's wholly *Not built* is let off, and so is one only a person can check, which the check lists. So are the files written before this, until each is rewritten. `cargo run -p spec-page` says "No test" beside a rule without one.

## Chosen over

- **A line in the test's doc comment, which `tools/policy` checks.** It needs no new crate, but a broken link fails only when the policy test runs, and not as the test is built.
- **One link for each test file.** It's almost free, but it can't say which rule a test holds, and tests of one feature are spread across several crates.
- **An ID written beside each rule.** It survives rewording, but adds markup to each rule, and a rule can then change completely without its tests being named.
- **Only the feature's file.** Nothing breaks, but nothing ties a test to what it's for.
- **The spec listing its tests.** The spec would grow with every test, which is what #3270 is undoing.

## What it costs

- **A proc-macro crate,** which each crate whose tests link takes as a dev-dependency, so the product never builds it.
- **Rewording a rule's words in bold breaks each test that names it** until its attribute is changed. That's the point, but it makes a rule's lead costlier to change.
- **Slugs are as long as a rule's words in bold,** which today's spec writes as whole sentences, a median of 16 words. A spec of decisions, with short leads, would have short slugs.
- **Every PR that changes the spec runs the full checks,** where one that changed only Markdown ran none.
- **An attribute can't go on a row of a test's table,** so a test whose rows hold several rules has an attribute for each.
