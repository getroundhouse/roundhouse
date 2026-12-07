# Starting processes

What macOS, Linux and Rust's `Command` do as a process starts another, found by experiment on macOS 27.2 and Ubuntu 22.04, or read from Rust 1.100's source. How a worker starts a terminal's shell, and how a process starts another detached from itself, in `crates/process/src/session/`, depend on it.

## macOS

- **A process with several threads that forks can crash in the child, inside `fork()` itself,** before the child runs anything. libSystem's handler for the child, `_notify_fork_child`, aborts with "os_once_t is corrupt", and the parent sees the child killed by SIGKILL. A worker's terminal shell has crashed this way, and so has a worker's `git`. So nothing a hub or a worker starts should fork it.
- **`posix_spawn` can't give the program it starts a controlling terminal.** Started in a new session with `POSIX_SPAWN_SETSID`, and with a PTY opened by its path as a file action, `sleep` had no controlling terminal, and nor did `zsh -c`. `/bin/sh` ends up with one only because it takes the terminal itself once it runs.
- **A program that calls `setsid`, and then `ioctl(TIOCSCTTY)` on a PTY it has open, takes the PTY as its controlling terminal, and keeps both its PID and the PTY through `exec`.** So a worker spawns the daemon in its `start-in-session` role, which takes the PTY and then execs the shell. node-pty, VS Code's terminal library, starts shells on a Mac through a helper the same way.
- **`posix_spawn` with `POSIX_SPAWN_SETSID` does start a program in a new session,** which leads it.

## Linux

- **`posix_spawn` with `POSIX_SPAWN_SETSID`, and a PTY opened as a file action, does give the controlling terminal,** since Linux gives a terminal to a session leader that has none when it opens one. Checked with glibc 2.35. A worker still starts its shell through the daemon's role there, so it starts one the same way on every Unix.

## Rust's `Command`

- **`spawn` uses `posix_spawn` only when nothing has to run in the child before `exec`.** It forks when the command has a `pre_exec` hook, a uid, gid or groups to switch to, or a chroot. It also forks when the command's environment sets `PATH` and the program is a bare name. On a Mac it forks when the command sets a working directory and the program's path is relative. portable-pty's `spawn_command` always sets a `pre_exec` hook, so it always forks.
- **`Command` can't start a program in a new session without forking, except on Linux with glibc.** `CommandExt::setsid` is unstable, and std asks `posix_spawn` for a new session only on that target, forking on every other. A `pre_exec` hook that calls `setsid` forks everywhere. So a client starts a hub, and `worker --detach` a worker, through the daemon's `start-in-session` role too, which leads a new session and then execs the program.
- **A child keeps the signals blocked on the thread that started it, and what this process ignores but SIGPIPE.** That holds whether `spawn` uses `posix_spawn` or forks, and through `CommandExt::exec`, none of which unblocks a signal, and all of which reset only SIGPIPE. So the daemon's `start-in-session` role unblocks every signal, and puts each back to its default, before it execs the program.
- **An interactive bash handles SIGHUP, SIGUSR1 and its other "terminating signals" itself, even when they were ignored as it started.** So a test that a program starts with every signal at its default can't use bash to show it. The test in `crates/process/src/session/tests.rs` starts `cat` with SIGINT ignored and blocked, and types Ctrl-C.
