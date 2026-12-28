# Roundhouse

An open source app for running coding agents in parallel, each in its own workspace. `docs/README.md` indexes the docs.

## Golden rules

### Treat complexity as a design signal

**When a solution introduces complexity, question the design and the requirement.** Is something missing from the model? Could a different representation, ownership boundary or abstraction make the problem disappear? Does the user need the guarantee we're trying to provide? If relaxing a requirement would yield a better tradeoff, prefer that option.

### Prefer the simplest safe recovery

**Is this actually a failure? If so, what are the consequences of doing nothing? Do they justify addressing it?** A failure doesn't inherently warrant a solution. If it does, consider whether the design can prevent it or make it harmless. What's the cheapest safe recovery? Is there a compelling reason to do more?

Sometimes it’s enough to tell the user what went wrong. If it’s safe to try again, they can repeat the action or use a Retry button.

## Rules

- **Commit only when the user asks,** and add a PR to the merge queue only when the owner asks.
- **Report only what you've verified,** and say what's unverified. "Running" only means an agent hasn't exited, so check processes and file timestamps before describing what it's doing.
- **Ask only about the owner's decisions** in `docs/standards/who-decides.md`, including dropping a requirement. Ask before acting. Use the question tool with one decision per question and two to four options with costs, recommendation first.
- **Put everything else the owner needs to see in the final message.** They may be in another workspace.
- **Owner docs and files enforcing standards need the owner's approval.** Propose changes when you see a better way.
- **Record findings and decisions in a doc or issue** as part of the work, per `docs/standards/documentation.md`. Keep them out of agent memory.
- **Update `docs/guide/` when a change alters a user-facing concept or workflow,** and `README.md` or the site where they say it, in the same PR. Search the guide for stale pages and build it if you change one.
- **Check git history before changing behaviour that looks odd or deliberate.** `docs/decisions/` records consequential choices.
- **Restructure what's in the way.** Don't copy a workaround you find. See `docs/standards/workarounds.md`.
- **Keep client data, credentials and private matters out of the repo.** Fixtures are synthetic, and docs use aggregate numbers only. `docs/standards/documentation.md` says what's private.
- **Conductor is an inspiration, not a spec.** Describe this product on its own terms. Don't copy Conductor's code, icons or other assets, use its name, or call this a clone or a replacement.

## Running things

**Run `cargo test --locked -p policy` locally, even for docs.** Also run the narrowest tests that cover the change, such as `cargo test --locked -p tool-sign-in chatgpt`. On a Mac, run the galleries the change could affect. Reuse passing results until inputs change, even before pushing. Leave broad checks to CI.

On a Mac, when only board files change, run `cargo run --locked -p boards -- gallery AREA/NAME ...` for the changed boards. For a deleted or renamed board, run `cargo test --locked -p boards gallery`. Shared drawing code needs all three galleries.

Building needs Zig 0.17 on the PATH. See `docs/reference/commands.md` for commands and prerequisites.

- **Say why with `--note` whenever you open the app** so people can tell copies apart. If stderr says "Quit by whoever had it open", don't investigate or reopen unless asked.
- **`cargo run` and `cargo test` use a separate hub** in `.context/dev`, isolated from the installed app.
- **Leave `dev`, `gallery`, `clips` and `site` in `.context/` to the tools that write them.**

## Read before you…

| Before you… | Read |
|---|---|
| start a new feature | `docs/standards/product-development.md` |
| write a doc, an issue, a PR or a comment | `docs/standards/writing.md`, `docs/standards/documentation.md` and `docs/standards/comments.md` |
| decide where a change goes | `docs/principles/state.md`, and the rest of `docs/principles/` for the part you're changing |
| change what a chat's rows say | `docs/principles/transcript.md` |
| write Rust | `docs/standards/rust.md` and `docs/standards/platforms.md` |
| add or migrate a client operation | `docs/principles/protocol.md`, `docs/principles/layers.md` and `docs/standards/concurrency.md` |
| write async code, start background work or change shutdown | `docs/standards/concurrency.md` |
| write a test | `docs/standards/testing.md` and `docs/standards/test-levels.md` |
| design or write UI | `docs/standards/design.md`, `docs/standards/gpui.md` and `docs/standards/components.md` |
| change the kit | `third_party/README.md` |
| add a dependency | `docs/standards/dependencies.md` |
| run a timing test | `docs/reference/performance.md` |
| split a change | `docs/standards/stacks.md` |
| leave something undone, or file, change or comment on an issue | `docs/standards/issues.md` |
| open a PR | `docs/standards/pull-requests.md` |
| push, queue or merge | `docs/standards/merging.md` |
| review a change | `docs/standards/reviews.md` |
| use one of the project's words | `docs/reference/terms.md` |
