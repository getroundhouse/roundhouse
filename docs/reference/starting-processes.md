# Starting processes

What macOS, Linux, Windows and Rust's `Command` do as a process starts another, found by experiment on macOS 27.2, Ubuntu 22.04 and Windows, or read from Rust 1.100's source.

## Windows

- **A [job object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) keeps track of a background command even after its parent exits.** A worker holds the only handle to each job. Closing that handle ends the processes in it, including when the worker dies. Windows assigns agents and scripts to their job at creation through `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Portable-pty starts the shell itself, so it joins its job before the terminal accepts input.
- **Closing the job can return before Windows releases a working directory.** With a background command still there, renaming the directory immediately after closing the job failed with sharing violation 32. The worker opens handles to the remaining processes before closing the job and waits on those handles with one shared deadline. The test in `crates/process/src/group_child/windows/tests.rs` renames the directory as soon as the wait returns.

## macOS

- **A process with several threads that forks can crash in the child, inside `fork()` itself,** before the child runs anything. libSystem's handler for the child, `_notify_fork_child`, aborts with "os_once_t is corrupt", and the parent sees the child killed by SIGKILL. A worker's terminal shell has crashed this way, and so has a worker's `git`. So nothing a hub or a worker starts should fork it.
- **`posix_spawn` can't give the program it starts a controlling terminal.** Started in a new session with `POSIX_SPAWN_SETSID`, and with a PTY opened by its path as a file action, `sleep` had no controlling terminal, and nor did `zsh -c`. `/bin/sh` ends up with one only because it takes the terminal itself once it runs.
- **A program that calls `setsid`, and then `ioctl(TIOCSCTTY)` on a PTY it has open, takes the PTY as its controlling terminal, and keeps both its PID and the PTY through `exec`.** So a worker starts its own executable in the `start-in-session` role, which takes the PTY and then execs the shell. node-pty, VS Code's terminal library, starts shells on a Mac through a helper the same way.
- **`posix_spawn` with `POSIX_SPAWN_SETSID` does start a program in a new session,** which leads it.
- **Starting a new session leaves the parent unchanged.** Whether the worker's parent exits can change [which SSH prompts 1Password shows immediately](1password.md). A worker adopted by PID 1 can still use [the desktop app's permissions](macos-permissions.md).

## Linux

- **`posix_spawn` with `POSIX_SPAWN_SETSID`, and a PTY opened as a file action, does give the controlling terminal,** since Linux gives a terminal to a session leader that has none when it opens one. Checked with glibc 2.35. A worker still starts its shell through that role there, so it starts one the same way on every Unix.

## Rust's `Command`

- **`spawn` uses `posix_spawn` only when nothing has to run in the child before `exec`.** It forks when the command has a `pre_exec` hook, a uid, gid or groups to switch to, or a chroot. It also forks when the command's environment sets `PATH` and the program is a bare name. On a Mac it forks when the command sets a working directory and the program's path is relative. portable-pty's `spawn_command` always sets a `pre_exec` hook, so it always forks.
- **`Command` can't start a program in a new session without forking, except on Linux with glibc.** `CommandExt::setsid` is unstable, and std asks `posix_spawn` for a new session only on that target, forking on every other. A `pre_exec` hook that calls `setsid` forks everywhere. The hub and worker each have a `start-in-session` role that leads a new session and then execs the program. A client uses the hub's to start a hub. `worker --detach` uses the worker's to start a worker.
- **A child keeps the signals blocked on the thread that started it, and what this process ignores but SIGPIPE.** That holds whether `spawn` uses `posix_spawn` or forks, and through `CommandExt::exec`, none of which unblocks a signal, and all of which reset only SIGPIPE. So the `start-in-session` role unblocks every signal, and puts each back to its default, before it execs the program.
- **An interactive bash handles SIGHUP, SIGUSR1 and its other "terminating signals" itself, even when they were ignored as it started.** So a test that a program starts with every signal at its default can't use bash to show it. The test in `crates/process/src/session/tests.rs` starts `cat` with SIGINT ignored and blocked, and types Ctrl-C.
