# Watching files

What the OS's file watchers do through `notify`, which a worker uses to watch a worktree's branches and its changes, as found by experiment or read from notify 9.0.1's source. `crates/worker/src/changes_watch/` and `crates/worker/src/branch_watch/` depend on it. The measurements behind the choice of watch on each platform are in #2393.

## Linux

- **inotify keeps one watch for each folder, whatever name it was watched by,** so a folder watched under a link's name as well as its own name is told of under one of them. notify follows links to folders unless told not to (`Config::with_follow_symlinks(false)`). On a shallow clone of the Linux kernel's tree, watched whole with links followed, 2 of 50 edits came back named under `scripts/dtc/include-prefixes/dt-bindings/`, a link to `include/dt-bindings/`, rather than under the file edited. With links not followed, and with a watch on each folder, none of the 50 was missed or named otherwise. Seen on kernel 6.12 and git 2.39.
- **A user's inotify watches are shared by all their processes,** up to `/proc/sys/fs/inotify/max_user_watches`, which a stock kernel sets from the machine's memory: 128,312 on a 16 GB VM. A watch on each folder of a 300,000-file `node_modules` takes some 150,000 of them, so a worker watches only the folders git doesn't ignore, and gives a worktree at most half of the limit.
- **A file written into a folder just made can come before the folder's watch,** which nothing then tells of. So a new folder means a new summary, which git reads in full.
- **A file's close is told of once the last process holding it closes it,** so it can be told of after what happened later. A process forked while the file was open, as when another thread starts git, holds it until it starts its program, since Rust opens files to close on exec. In the worker's watch tests, run six at a time on kernel 6.12, one file's `IN_CLOSE_WRITE` came after a folder made once the file was written, in 1 of 36 runs, which that would explain.

## macOS

- **FSEvents tells of a whole tree for about the same at any size,** about 2 ms and 1 MB to start. It names paths with every link followed, so `/tmp` is `/private/tmp`, and a watch compares what it's told with the worktree's path canonicalized.
- **notify refuses to watch more folders than a twelfth of the process's limit on open files,** counted over all its watchers, since past about a tenth, macOS closes a file the process is using. A folder inside one watched whole doesn't count. With the limit at 256, 213 folders could be watched, as macOS 27.3 raises it to 2,560 once a watch starts. Past that, a worker reads the worktree or its branches on a timer.

## Windows

- **notify gives each watch a buffer of 64 KB for `ReadDirectoryChangesW`,** and tells of one that overflowed as a rescan, which starts the worktree's watch again. With notify's thread held up while 3,000 files were written, it said so each time, on Windows Server 2025 and on Windows 11 for ARM. notify 8.2.2 lost the same changes without saying so.
- **A worker watches each folder at the top of a worktree that git doesn't ignore on its own,** rather than the top with all in it, so a build writing into `target/` doesn't fill the buffer. How often it would hasn't been measured with notify 9.
- **Dropping a watcher only tells notify's thread to stop.** That thread then cancels each read and closes each folder's handle, so a folder can still be open a moment after the watcher has gone.
