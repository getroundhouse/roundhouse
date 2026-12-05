# Who decides

Which decisions are the owner's and which are the agents', how an owner doc changes, and how an agent proposes a change to one. `docs/README.md` says which docs are the owner's.

The owner decides what the product is: what it does, how it looks, how fast it is and how it should feel. The owner also decides its high-level architecture and the big technical choices, such as the UI framework. The architecture is the parts and how they fit together: who owns each piece of state, the interfaces between parts, what's stored or sent, and how a failure in one part is kept from the others. And the owner decides the standards everything is built to, including the files that enforce them: the lints in `Cargo.toml` and `clippy.toml`, `rustfmt.toml`, `rust-toolchain.toml`, and `tools/policy`. Agents decide everything else, and keep the reference docs, which record facts they find.

An owner doc, or a file that enforces a standard, changes only with the owner's approval, given in the PR or in conversation.

When work needs a choice nobody has made, an agent makes the smallest reasonable one. Two kinds go to someone first instead: a choice of architecture, which it asks the owner about, as `AGENTS.md` says, and how something looks, which is put on the design's board to decide, as `docs/standards/design.md` says. The agent records the choice in the same PR, where "Where a sentence goes" in `docs/standards/documentation.md` puts it:

| The choice is | It goes in | Until the owner confirms it |
|---|---|---|
| A rule of what a person experiences | The spec, with no mark | The PR doesn't merge |
| A detail of how a rule is carried out | The test that holds it, linked to the rule with `unconfirmed`, as `docs/standards/testing.md` says | The mark stays, and the spec's page lists it under its rule |
| A choice that recurs across features, or a rule for how code is written | The principles or the standards, marked *Unconfirmed* | The mark stays |
| A fact about a system this project doesn't own | A reference doc | Nothing, since agents decide these |
| Anything else | The code, with a comment where the reason isn't plain from it | Nothing, since agents decide these |

A PR with a choice to confirm lists it and has the `needs/owner` label, as `docs/standards/pull-requests.md` says, and the owner confirms it there. So a mark is only for a choice merged without that. Confirming a choice, and changing or removing a confirmed one, are the owner's.

Agents push and merge as the owner's GitHub account, so GitHub can't tell them apart. This holds by convention, and nothing enforces it.

Two marks show where an owner doc and the product stand apart. *Not built* ends a rule that's decided and not in the product yet. *Unconfirmed* ends one an agent chose that the owner hasn't confirmed, and `unconfirmed` in a test's link to a rule marks the choice that test holds.

What the owner has decided isn't fixed. An agent that sees a better way, in the product, the architecture or a standard, says so rather than quietly working around it or going along with it. A small change goes in a PR that changes the doc, with the reasoning, and waits for the owner. A larger one is an issue labelled `kind/question` and `needs/owner`, saying what's decided, what would be better, the evidence, what switching costs, and a recommendation. Until the owner agrees, the work follows what's decided. Every rule gives its reason, so it can be challenged, and a proposal the owner turned down comes back only with something new.

Four searches cover everything waiting on the owner:

| Queue | What's in it | Search |
|---|---|---|
| Decisions | Questions only the owner can answer | [Issues with `needs/owner` and `kind/question`](https://github.com/getroundhouse/roundhouse/issues?q=is%3Aissue+is%3Aopen+label%3Aneeds%2Fowner+label%3Akind%2Fquestion) |
| Tasks | What only the owner can do, such as trying something by hand | [Issues with `needs/owner` that aren't questions](https://github.com/getroundhouse/roundhouse/issues?q=is%3Aissue+is%3Aopen+label%3Aneeds%2Fowner+-label%3Akind%2Fquestion) |
| Unconfirmed | Agents' choices in owner docs and in tests, waiting to be confirmed | [*Unconfirmed* in `docs/`](https://github.com/search?q=repo%3Agetroundhouse%2Froundhouse+path%3Adocs+Unconfirmed&type=code), which also finds this doc and the spec's README, which define the mark. `cargo run -p spec-page` lists each rule's tests, marking those unconfirmed |
| Approvals | PRs that change an owner doc or a standard | [PRs with `needs/owner`](https://github.com/getroundhouse/roundhouse/pulls?q=is%3Apr+is%3Aopen+label%3Aneeds%2Fowner) |

From a terminal, `gh issue list -l needs/owner` shows the first two, `git grep Unconfirmed docs` and `cargo run -p spec-page` the third, and `gh pr list -l needs/owner` the last.
