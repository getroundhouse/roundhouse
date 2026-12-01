# Comments

What a comment in code says, in any language. `docs/standards/writing.md` says how to word one, and "Docs" in `docs/standards/rust.md` what a Rust item's doc holds.

**The reader** has the code in front of them, and has never seen an earlier version of it or the PR that wrote it.

**The test:** would someone write this comment if the code had always been this way? If not, what it says goes in the PR, where git keeps it with the commit.

## Rules

- **Say what the code can't:** why it's this way when another way looks simpler, or what it depends on outside itself. "Waits for the second line, since the agent prints the first before it reads its config" tells the reader why the obvious wait is wrong.
- **Don't repeat the code.** "Retries three times" above `for _ in 0..3` tells the reader nothing.
- **Don't say what the code used to do.** "Uses a channel now, rather than a lock" is only true beside the diff. Where the lock is the choice a reader would expect, say why it's wrong: "A channel, since a lock held here would stop the hub's loop."
- **Don't tell the story of a bug.** Say what the fix is built around, not what went wrong or how it was found. "Retries once, since the server drops the first request on a new connection" stays true. "Retries, since the upload failed three times in CI" is the PR's.
- **Don't leave a note of what's left to do.** What a change leaves undone is filed as an issue, as `docs/standards/issues.md` says.
