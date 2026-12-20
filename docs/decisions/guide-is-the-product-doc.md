# The guide is the product doc, and tests hold the detail

**Status:** Decided. The feature spec prose and spec-linking tooling are removed; rewriting `docs/guide/` to this level is next.
**First recorded:** 2026-12-06.

`docs/guide/` is the product documentation, owned by the owner, written for someone using Roundhouse. Detailed product behaviour is held by plain tests and by the gallery's screenshots, rather than by a separate prose spec.

Local reasoning lives in code comments and git commit messages. Consequential choices—ones costly to reverse, shaping features or architecture, or settled after weighing real alternatives—go in `docs/decisions/`. Pre-build alignment lives in GitHub issues, proposals and design boards, which close when the work ships.

`docs/spec/` no longer holds feature prose. Only `look.md`, `components.md` and `screens/` remain there until the design work moves them. `speed.md` becomes `docs/principles/performance.md`, with its measurement bars kept in `docs/reference/performance.md`.

By 2026-12-06, `docs/spec/` had reached about 120,000 words while `docs/guide/` repeated much of it at 46,000 words. Rewriting seven areas of `docs/spec/` under per-file limits and `#[spec(...)]` links shrank spec prose by only 6%, increased the rule count by 21%, split 9 files into 40, and added thousands of lines of link attributes. A separate rule-by-rule spec has no external reader to force editing, so every edge case stays.

## Chosen over

- **Rewriting `docs/spec/` into short feature files linked to tests with `#[spec(...)]`.** Tried across seven areas. Splitting satisfied per-file limits without raising the level, and `tools/spec-link`, `tools/spec-index` and `tools/spec-page` added build, maintenance and PR overhead for every session.
- **Keeping `#[spec(...)]` or a coarse product-behaviour tag with a generated catalogue.** Moving an unread `*Unconfirmed*` queue from Markdown into Rust attributes creates a second queue nobody reviews. Descriptive test names, `git blame`, and PR review handle this without proc macros.
- **Keeping screen-by-screen reference pages in `docs/guide/reference/`.** Those pages duplicated the old spec, down to internal thresholds and edge cases. Reference pages are only for lookup tables such as keys, the command line, configuration and data locations.

## What it costs

- **Editorial work on `docs/guide/`.** The existing guide was generated from the spec and needs trimming to stay high-level and useful to readers.
- **No exhaustive written list of every edge case.** Agents learn detailed behaviour from the code, the tests and `git log`, rather than from a prose catalogue.
- **Pre-build specs are temporary.** Ideas settled in issues and proposals are archived with them once shipped, leaving only the guide, tests, commit history and consequential decision records.
