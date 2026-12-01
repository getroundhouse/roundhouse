# Comments

What a comment in code says, in any language. `docs/standards/writing.md` says how to word one, and "Docs" in `docs/standards/rust.md` what a Rust item's doc holds.

**The reader** has the code in front of them, and has never seen an earlier version of it or the PR that wrote it.

**Most code needs no comment.** Write one only where that reader would get the code wrong, or have to ask, without it, and say only what they'd need, in a sentence or two.

**A comment needs a reason to stay, and deleting one needs none.** A change reads every comment in the code it touches, and deletes or shortens each one this standard rules out, whoever wrote it, as it would remove dead code.

## When one is needed

- **A choice that looks wrong or arbitrary,** such as a value, an order, or a simpler way not taken. A 15 s timeout on a fetch says "long enough for a fetch over a slow connection, and short enough that a hung remote doesn't stall making a worktree". Passing a password through the environment says "since a command line is visible to every process".
- **What the code depends on outside itself,** such as how another program or a service behaves: "The server drops the first request on a new connection, so this retries once."
- **What a caller must know that the signature can't say,** as "Docs" in `docs/standards/rust.md` says.

## Keeping it short

- **Don't repeat the code.** "Retries three times" above `for _ in 0..3` tells the reader nothing, and neither does a doc that restates a well-named item's name.
- **Name it instead.** A comment that says what a value or a block is becomes the name of a constant or a function.
- **Say it once.** Where the same choice is made in two places, one comment says why, and the other says nothing, rather than "as in `ci.yml`".
- **Give the reason, not the evidence.** "Split four ways, since on one runner the tests take up to 15 minutes" is enough. Each runner's timings go in the PR.
- **A doc reads on its own.** It says what the item is or does, rather than finishing a sentence the item's name starts. Above `play`, "Plays from where it's paused, or from the start once it's at the end," not "Or from its start if it's at its end." A phrase that says what a value is, such as "In pixels", is fine.

## What goes in the PR or an issue instead

**The test:** would someone write this comment if the code had always been this way? If not, what it says goes in the PR, where git keeps it with the commit.

- **What the code used to do.** "Uses a channel now, rather than a lock" is only true beside the diff. Where the lock is the choice a reader would expect, say why it's wrong: "A channel, since a lock held here would stop the hub's loop."
- **The story of a bug.** Say what the fix is built around, not what went wrong or how it was found. "Retries once, since the server drops the first request on a new connection" stays true. "Retries, since the upload failed three times in CI" is the PR's.
- **What's left to do.** What a change leaves undone is filed as an issue, as `docs/standards/issues.md` says. Code that looks wrong until an issue is done says why, and names the issue, so the reader knows it's temporary: "510 rather than 500, since font-kit finds Regular for 500 on a Mac, until #1951 fixes its table."
- **Who decided, and when.** The reason stays in the comment, and the decision's record is its issue.
