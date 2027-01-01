# Reviews

**Look first at what makes the change complicated.** A fresh reviewer can question assumptions the builder takes for granted. Agents copy what they find, so a workaround can become the pattern for the next change.

State ownership, interfaces and failure isolation cost the most to change later. Sound structure prevents whole classes of bugs. A local bug usually costs about as much to fix later.

## When

Review only when the owner asks. Use the lanes they name. If they name none, assign one fresh reviewer as follows.

- **Words only** — Docs and Design.
- **Other changes** — Architecture, Correctness and Tests.

Each reviewer is a fresh agent and can cover several lanes. If there are several reviewers, run them in parallel.

## How

**Brief each reviewer.** Give them the task, lanes, this guide, checkout, diff and PR description. Without a description, explain the goal and why the builder chose this design. Omit the builder's chat. Diff from the base commit, using the PR below for a stacked PR. Name that commit and any new files missing from the diff.

**For a whole stack**, use a fresh reviewer who didn't review the design. Diff from the stack's base to its top. Identify merged PRs and include the planning issue, each PR description and the design verdict.

**Read the description for intent.** Skip a claim-by-claim audit. If code and description disagree, flag broken promises against the code and inaccurate descriptions as minor.

**Leave the checkout untouched.** Don't create another. Judge tests from the code and the builder's account of the checks.

**Apply the [golden rules](../../AGENTS.md#golden-rules) to the change and your proposed fixes.** In each assigned lane, use [the index](../README.md) to find and read the relevant principles and standards. Trace each guarantee from its owner to its callers. Do callers assume more than the owner promises? Do they recheck or retest what the owner already guarantees? The lane lists are starting points. Give anything outside your lanes one line.

For example, if a rename times out, [the caller doesn't know the outcome](../principles/protocol.md#mutations) and [the handler can keep running](concurrency.md#choose-an-owner). Could an automatic retry overwrite a newer name?

## Findings

**A failure scenario alone isn't a finding.** Trace the failure through existing safeguards. Separate observations from inferences. Exclude scenarios the implementation prevents. Apply the same test to failures that suggest structural problems.

What would the user lose if nothing changed? Does the product already handle the outcome? Could the user safely retry? Could the same thing happen immediately after success? Explain why the consequence warrants extra complexity.

**Cite the passage** when a finding relies on a rule and show where the change breaks it. A citation alone doesn't determine severity. Existing code and tests show what happens. Ask whether that behavior is worth preserving.

### Must fix

- **Wrong structure** by the [Architecture](#architecture) checks. Would better structure prevent the bug? Would the same mistake be easy to make elsewhere? Would fixing it change a signature, type, owner, protocol or stored form others rely on? Fix the structure at the source.
- **The intended case fails** or its test can't fail.
- **Irreversible harm** of the kinds in [Correctness](#correctness).
- **A false rule** other work relies on. Agents copy rules too.

Give the file and item or lines, the problem and its consequence in a sentence or two, and an actionable fix. Name the requirement or assumption behind it. Would dropping it simplify the fix, and at what cost?

### Minor

Give other worthwhile findings one line each with the location. Examples include a local bug in sound structure, an inaccurate comment or PR description, and a small breach of a standard.

### Decisions and suggestions

**Flag complexity in the change or a proposed fix**, even when the code works. What requirement or assumption calls for it? Could a different model or ownership boundary remove it? Give the simplest safe alternative and what the user would give up.

Send findings to the builder. [File nothing](documentation.md#github). Say when there are no findings. End with **For the owner:** covering decisions and suggestions outside the findings, including nearby problems the change didn't cause and opportunities to improve the product or code. Say if there's nothing to add.

## Until it's done

1. The builder keeps the reviewed diff and verifies each finding and tradeoff against the change.
2. **Ask the owner before adding or keeping complexity.** This covers every unsettled choice in the design or a fix of any severity, even if the direction stays the same. Agreement on the problem leaves the remedy open.
3. Explain what extra states, coordination, special cases or recovery paths buy. Recommend the simplest safe option and explain the cost to the user. Ask before changing direction or dropping a requirement too. Continue any work that doesn't depend on the answer.
4. Fix each must fix or explain why it's wrong or why the downside is worth accepting. Give each answer a paragraph in [PR part 3](pull-requests.md#description) or, without a PR, in the report.
5. Fix every bug the change caused. Address minor findings when the fix takes a few lines and is plainly right. For other bugs, follow [When to file](issues.md#when-to-file). Drop remaining minor findings.
6. Check fixes like any other work.

Use fresh reviewers to check fixes or repeat the review only when the owner asks. Waiting for successive reviewers to find nothing can go on indefinitely.

## What the owner hears

The builder asks about [owner decisions](who-decides.md) as they arise and reports once at the end. A review alone calls for no full checks, commit or PR. Include the following.

- Findings and fixes, must fixes first, a line or two each.
- Rejected must fixes and accepted downsides, with reasons.
- Owner decisions and outstanding confirmations, including owner doc changes.
- Each **For the owner** section in full, with the builder's assessment.
- Issues for bugs filed and reasons for dropping others.
- Reviewer count, lanes and whether fixes were checked.

See [PR reporting](pull-requests.md#description) and [manual checks](manual-checks.md).

## Lanes

### Design

The builder writes PR parts 2 and 3 first, with a paragraph explaining each rejected approach. Review them before coding, when changing course costs least.

- Is the problem a symptom? Does existing code solve it, or could we extend it?
- Who [owns the state](../principles/state.md)? How does failure spread? What bounds each wait if a dependency stalls or fails? What else waits behind it?
- Which guarantees exceed user needs? What code, state, coordination and tests would disappear without them? What would users notice?
- Does the design work for [every client offering the feature](../principles/layers.md#where-a-change-goes) and for local and remote workspaces? Does it leave room for what the principles require that hasn't been built?
- Does it silently change an owner doc? Follow [Who decides](who-decides.md).
- Which PR commits each stored or wire format, migration or [protocol break](../principles/versions.md)? Are the [stack splits and order](stacks.md) right?

Review a written rule as a design. How could an agent misapply it on either side of the boundary?

Conclude with **go ahead**, **go ahead with changes** or **rethink**. Describe the better approach when recommending changes.

### Correctness

Assume the build and tests pass. Check the intended case and irreversible harm.

- Wrong conditions, bounds or input assumptions.
- Lost or corrupted data. Check migrations on large stores and anything an older build could have stored. Check readers of old rows too.
- Lost work such as prompts or agent output, irreversible actions such as pushes, merges or deletes, and exposed credentials.
- [Older and newer hubs paired with clients or workers](../principles/versions.md) in both directions. Published builds can't change.

Don't hunt for other edge cases. Report any you notice that meet the bar in [Findings](#findings) as minor unless they point to a structural problem.

### Tests

**What does each test establish, and is it worth protecting here?** Before asking for another [test](testing.md), explain what can still go wrong given the design's guarantees, what the user would lose and why existing checks fall short.

- Could an assertion pass either way? Check waits satisfied by a previous result, coincidentally equal values such as places and `seq`s, and preservation checks where nothing could remove the item.
- Does a fake hide real behavior? Compare the fake agent with [Claude CLI behavior](../reference/claude-cli.md) and [captured output](../../crates/agents/tests/).
- Could a [narrower test](test-levels.md) prove the same thing? What risk does this caller or combination of parts introduce? Flag repeated coverage of shared behavior. If only an input or assertion differs, name the test that should take the case.
- Did someone make a test pass by hiding a failure? Check [sleeps, retries and longer timeouts](workarounds.md) for justification and [flaky tests](merging.md#a-flaky-test) for weakened assertions.

### Architecture

Look for the smallest clear design that works. Lead with findings that remove code.

- Wrong [state owner](../principles/state.md) or multiple writers, such as clients keeping or reconstructing facts the hub should record.
- Unbounded waits or stalled independent work. If a request hangs, check shared loops, tasks, budgets and [command handles](gpui.md).
- Processes, workers, subscriptions, tasks or records with no owner responsible for ending them when no longer needed.
- Interfaces that invite misuse or abstractions that expose what they should hide.
- Fixes that patch symptoms while leaving the cause elsewhere.
- New coupling or broken [layer or dependency rules](../principles/layers.md).
- Duplicate mechanisms, helpers, types, constants, wording or fixtures. Search for the original and say where it is. [Extend existing mechanisms](rust.md).
- Boards duplicating app UI. [Share components](design.md) and reserve scenes for context.
- [Crates and modules](rust.md#crates-and-modules), files, traits or functions that serve no purpose or do several jobs. A [type for a distinct meaning](rust.md#types) earns its place.
- Requirements whose benefit doesn't justify their cost.
- New or rewritten rules other work relies on. Judge their design. Without a Docs reviewer, check for rules the change invalidates too.
- [Workarounds](workarounds.md) without justification, copied workarounds and signs of [working around the kit](gpui.md).

Check the writing too.

- Repetition, dead code, unused parameters, leftover debugging and stale comments.
- Unclear names or misuse of [project terms](../reference/terms.md).
- [Docs](rust.md#docs) repeating names and types. Check [comments](comments.md) throughout touched code, including existing ones that repeat code or recount changes.
- [Rust](rust.md) and [GPUI](gpui.md) rules outside `rustfmt` and Clippy coverage.

### Docs

Read changed docs before the PR description to see them as readers will.

- Check for contradictions and inaccuracies across `docs/`, `AGENTS.md` and READMEs. Check the guide for stale advice and details that belong in tests.
- Check [owner approvals](who-decides.md), including *Unconfirmed* for agent choices in principles or standards and `needs/owner` for owner doc changes.
- Look for anything [Documentation](documentation.md) excludes, such as dates, “yet” and issue numbers. Look for missing [terms or meanings](../reference/terms.md).
- Apply [Writing](writing.md) to docs, comments and the PR description. Use precise names and technical terms. Start with what happens. Flag unclear references and details the reader won't act on. Quote the passage and give a rewrite or identify the point to cut.

### Stack

Compare the whole stack with its design. Leave single-PR findings to that PR's reviewers.

- Were departures justified?
- Do writers and readers agree? Check unused fields, facts reconstructed downstream, repeated conversions, inconsistent names and [ownership](../principles/state.md) across layers.
- Does code needed only [between PRs](stacks.md) exceed what's allowed or survive at the top?
- At the top, does each [message](../principles/protocol.md#peers-on-different-builds) have one serialized form? Are obsolete readers gone?
- Do [supported versions](../principles/versions.md) work together? Does migration produce the same result as the live path for identical input?
- What risks arise only when the layers work together? Do they warrant a test across layers? Are docs true at the top?
