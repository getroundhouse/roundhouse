# Commands

A shell command the agent ran.

- **On its line:** what the agent said it was doing, then the command. For example, "Run the tests" and then `cargo test`.
- **Opened:** the whole command, then what it printed. The command is faded, because the line has already said what it does, and what it printed is what you opened it to read.

  **Commands: one that failed, one opened that printed nothing, one the agent didn't describe, and two too long for their line, one of them opened to show it whole.** *Unconfirmed.*

  ![Commands, one opened with its output](../../screens/tool-commands.png)

- **Only commands:** a button copies the command, so you can run it yourself. A command that didn't finish normally says how it ended: `Timed out`, `Stopped`, or `Went on in the background` when the agent left it running.
