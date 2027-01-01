# Roundhouse

An open source app for running coding agents in parallel, each in its own workspace. `docs/README.md` indexes the docs.

## Golden rules

### Treat complexity as a design signal

**When a solution introduces complexity, question the design.** Is the complexity inherent in the problem or a consequence of how we've modeled it? Is something missing from the model? Could a different representation, ownership boundary or abstraction make the problem disappear?

### Question the requirement

**Does the user need what we're trying to provide?** What would they lose without it? Does the benefit justify the complexity of implementing, testing and maintaining it? If relaxing a requirement would yield a better tradeoff, prefer that option.

### Establish guarantees once and trust them

**As the implementer of an abstraction, make it worthy of trust.** Give each guarantee a clear owner. Prefer designs that make guarantees hold by construction. Make it easy for callers to understand what they can rely on.

**As the consumer of an abstraction, extend it that trust.** When a guarantee is missing, consider strengthening the abstraction responsible for it. Repeated defensive checks, workarounds and tests across callers are a sign that something may be missing from the design.

Before adding a check, fallback or test, ask **if every dependency fulfilled its guarantees, could this still go wrong?**

### Prefer the simplest safe recovery

**Is this actually a failure? If so, what are the consequences of doing nothing? Do they justify addressing it?** A failure doesn't inherently warrant a solution. If it does, consider whether the design can prevent it or make it harmless. What's the cheapest safe recovery? Is there a compelling reason to do more?

Sometimes it’s enough to tell the user what went wrong. If it’s safe to try again, they can repeat the action or use a Retry button.

## Rules

- **Commit only when the user asks,** and add a PR to the merge queue only when the owner asks.
- **Report only what you've verified,** and say what's unverified. "Running" only means an agent hasn't exited. Check processes and file timestamps before describing its work.
- **Ask only about [owner decisions](docs/standards/who-decides.md)**, including dropping a requirement. Ask before acting. Use the question tool with one decision per question and two to four options with costs, recommendation first.
- **Include everything else the owner needs in the final message.** They may be in another workspace.
- **Owner docs and files enforcing standards need owner approval.** Propose improvements.
- **Record findings and decisions in [docs or issues](docs/standards/documentation.md).** Keep them out of agent memory.
- **When user-facing concepts or workflows change**, update `docs/guide/` and any affected `README.md` or site text in the same PR. Search for stale pages. Build the guide after editing it.
- **Check git history before changing surprising or deliberate behavior.** See [decisions](docs/decisions/).
- **Restructure what's in the way.** Never copy a [workaround](docs/standards/workarounds.md).
- **Keep client data, credentials and [private matters](docs/standards/documentation.md#kept-private) out of the repo.** Use synthetic fixtures. Docs use aggregate numbers only.
- **Conductor is inspiration only.** Describe this product on its own terms. Don't copy Conductor's code, icons or other assets, use its name, or call this a clone or a replacement.

## Running things

**Run `cargo test --locked -p policy` locally, even for docs.** Run the narrowest relevant tests. Reuse passing results until inputs change, even before pushing. Leave broad checks to CI.

**On a Mac, run affected galleries.** Shared drawing code needs all three. For board-only changes, run `cargo run --locked -p boards -- gallery AREA/NAME ...` for changed boards and `cargo test --locked -p boards gallery` for deletions or renames.

- [Building](docs/reference/commands.md) needs Zig 0.17 on the PATH.
- **Explain each app launch with `--note`** to distinguish copies. If stderr says "Quit by whoever had it open", don't investigate or reopen unless asked.
- `cargo run` and `cargo test` use an isolated hub in `.context/dev`. Leave `dev`, `gallery`, `clips` and `site` in `.context/` to their tools.

## Before you start

Follow every row that applies.

| Task | Guides |
|---|---|
| New feature | [Product development](docs/standards/product-development.md) |
| Docs, issues, PRs or comments | [Writing](docs/standards/writing.md), [documentation](docs/standards/documentation.md), [comments](docs/standards/comments.md) |
| Deciding where a change belongs | [State](docs/principles/state.md) and relevant [principles](docs/principles/) |
| Chat rows | [Transcript](docs/principles/transcript.md) |
| Rust | [Rust](docs/standards/rust.md), [platforms](docs/standards/platforms.md) |
| Client operations | [Protocol](docs/principles/protocol.md), [layers](docs/principles/layers.md), [concurrency](docs/standards/concurrency.md) |
| Async, background work or shutdown | [Concurrency](docs/standards/concurrency.md) |
| Tests | [Testing](docs/standards/testing.md), [test levels](docs/standards/test-levels.md) |
| UI | [Design](docs/standards/design.md), [GPUI](docs/standards/gpui.md), [components](docs/standards/components.md) |
| gpui-kit changes | [Third-party code](third_party/README.md) |
| New dependency | [Dependencies](docs/standards/dependencies.md) |
| Timing tests | [Performance](docs/reference/performance.md) |
| Splitting changes | [Stacks](docs/standards/stacks.md) |
| Unfinished work or issues | [Issues](docs/standards/issues.md) |
| Opening PRs | [Pull requests](docs/standards/pull-requests.md) |
| Pushing, queuing or merging | [Merging](docs/standards/merging.md) |
| Reviews | [Reviews](docs/standards/reviews.md) |
| Project terminology | [Terms](docs/reference/terms.md) |
