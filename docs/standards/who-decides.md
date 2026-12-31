# Who decides

Which decisions are the owner's and which are the agents', how an owner doc changes, and how an agent proposes a change to one. `docs/README.md` says which docs are the owner's.

The owner decides what the product is: what it does, how it looks, how fast it is and how it should feel. The owner also decides its high-level architecture and the big technical choices, such as the UI framework. The architecture is the parts and how they fit together: who owns each piece of state, the interfaces between parts, what's stored or sent, and how a failure in one part is kept from the others. And the owner decides the standards everything is built to, including the files that enforce them: the lints in `Cargo.toml` and `clippy.toml`, `rustfmt.toml`, `rust-toolchain.toml`, and `tools/policy`. Agents decide everything else, and keep the reference docs, which record facts they find.

An owner doc, or a file that enforces a standard, changes only with the owner's approval, given in the PR or in conversation.

When work needs a choice nobody has made, an agent makes the smallest reasonable one, with these exceptions.

- Ask the owner before choosing an architecture or dropping a requirement, as `AGENTS.md` says.
- During [a review](reviews.md#until-its-done), ask the owner before adding complexity or keeping it in the change. The owner decides whether the benefit justifies the cost.
- Put choices about how something looks on the design's board, as `docs/standards/design.md` says.

The agent records the choice in the same PR, where "Where a sentence goes" in `docs/standards/documentation.md` puts it:

| The choice is | It goes in | Until the owner confirms it |
|---|---|---|
| A user-facing concept, workflow or lookup | The guide (`docs/guide/`), with no mark | The PR waits for the owner's approval |
| Detailed product behaviour or an edge case | The test that holds it, named in plain words | Listed under **Needs the owner** in the PR |
| A choice that recurs across features, or a rule for how code is written | The principles or the standards, marked *Unconfirmed* | The mark stays |
| A consequential decision among real alternatives | A decision record (`docs/decisions/`) | The PR waits for the owner's approval |
| A fact about a system this project doesn't own | A reference doc | Nothing, since agents decide these |
| Anything else | The code, with a comment and commit message where the reason isn't plain | Nothing, since agents decide these |

A PR with an owner-doc change or a product choice to confirm lists it under **Needs the owner** and gets the `needs/owner` label, as `docs/standards/pull-requests.md` says. Confirming a choice, and changing or removing a confirmed one, are the owner's.

Agents push and merge as the owner's GitHub account, so GitHub can't tell them apart. This holds by convention, and nothing enforces it.

Two marks show where an owner doc and the product stand apart. *Not built* ends a rule that's decided and not in the product yet. *Unconfirmed* ends one an agent chose in the principles or standards that the owner hasn't confirmed.

What the owner has decided isn't fixed. An agent that sees a better way, in the product, the architecture or a standard, says so rather than quietly working around it or going along with it. A small change goes in a PR that changes the doc, with the reasoning, and waits for the owner. A larger one is an issue labelled `kind/question` and `needs/owner`, saying what's decided, what would be better, the evidence, what switching costs, and a recommendation. Until the owner agrees, the work follows what's decided. Every rule gives its reason, so it can be challenged, and a proposal the owner turned down comes back only with something new.

Four searches cover everything waiting on the owner:

| Queue | What's in it | Search |
|---|---|---|
| Decisions | Questions only the owner can answer | [Issues with `needs/owner` and `kind/question`](https://github.com/getroundhouse/roundhouse/issues?q=is%3Aissue+is%3Aopen+label%3Aneeds%2Fowner+label%3Akind%2Fquestion) |
| Tasks | What only the owner can do, such as trying something by hand | [Issues with `needs/owner` that aren't questions](https://github.com/getroundhouse/roundhouse/issues?q=is%3Aissue+is%3Aopen+label%3Aneeds%2Fowner+-label%3Akind%2Fquestion) |
| Unconfirmed | Agents' choices in principles and standards waiting to be confirmed | [*Unconfirmed* in `docs/`](https://github.com/search?q=repo%3Agetroundhouse%2Froundhouse+path%3Adocs+Unconfirmed&type=code), which also finds this doc, which defines the mark |
| Approvals | PRs that change an owner doc or a standard | [PRs with `needs/owner`](https://github.com/getroundhouse/roundhouse/pulls?q=is%3Apr+is%3Aopen+label%3Aneeds%2Fowner) |

From a terminal, `gh issue list -l needs/owner` shows the first two, `git grep Unconfirmed docs` the third, and `gh pr list -l needs/owner` the last.
