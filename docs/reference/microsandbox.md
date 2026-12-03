# microsandbox

How microsandbox behaves under the adapter, as found on a Mac Studio with Apple silicon on macOS 27.2.1, run as a launch daemon as a user who isn't an administrator. It was found with microsandbox 0.7.16, but for the lines that name library 0.8.3, which ran Homebrew's `msb` 0.8.2. `docs/decisions/microsandbox-adapter.md` says why the adapter embeds its library, and how a sandbox's worker reaches the hub.

- **The library runs each VM in a process of its own,** `msb machine`, which it finds from `MSB_PATH`, a path it's given in code, its configuration, or its home, `~/.microsandbox`, with `libkrunfw` beside it. Homebrew's `msb` is signed with `com.apple.security.hypervisor` and `com.apple.security.cs.disable-library-validation`, and the program calling the library needs neither.
- **The library refuses an `msb` newer than itself.** Library 0.7.16 with `msb` 0.8.2 fails to make a sandbox, with "no tested sandbox launch contract for runtime 0.8.2". Library 0.8.3 with the same `msb` makes, starts, stops and removes sandboxes. No other pair was tried. Homebrew updates `msb` by itself, so the pair on a hub's machine changes without the adapter changing.
- **A sandbox outlives the program that made it.** `msb machine` leads a process group of its own, and a later program reconnects to the sandbox by name. With library 0.8.3, that holds for one made detached and for a stopped one started detached, through the hub and its adapter being killed.
- **A process run in a sandbox ends with the session that ran it,** unless it starts itself in a session of its own, as `roundhoused worker --detach` does.
- **A session stays open while anything holds its stdout or stderr,** after the process it ran has exited. So the worker `--detach` starts gives up both, and writes its log to the file `--log` names.
- **A UDP port forwarded into a sandbox, with the builder's `port_udp`, is bound on the host's `127.0.0.1`,** and a QUIC connection the host opens to it is direct: 7 ms to connect, 0.4 ms pings, and about 68 MB/s each way, as #2451 found. UDP from the sandbox out to the host, to its gateway or `host.microsandbox.internal`, never arrives, since microsandbox relays a sandbox's outbound UDP in user space. So the worker advertises the host's end of the forwarded port, and the hub opens the direct path. With library 0.8.3, the hub's packets to a worker went to the forwarded port on `127.0.0.1` too.
- **Booting `ubuntu:24.04` takes about two seconds,** and setting it up with the adapter's script about twenty. Writing a 64 MiB worker into a running sandbox took a tenth of a second. With library 0.8.3, making a sandbox and setting it up took about thirty seconds in all, and writing a 96 MiB worker into it about one.
- **A stopped sandbox keeps its disk, and starts again in under a second.** With library 0.8.3, the hub asked a workspace whose sandbox was stopped for its diff, and had the answer 0.8 s later, from a worker it started in the sandbox once the adapter had started that.
- **A sandbox's root disk is 4 GB unless it's made with another size.** With library 0.8.3, setting one up with the adapter's script and cloning a small repository left 3 GB of it free.
- **A stock `ubuntu:24.04` has `bash`, `ps` and glibc 2.39, but no `git`, `curl` or CA certificates.** The Linux worker from a release, built on Ubuntu 22.04, runs in it, needing only `libc`, `libm` and `libgcc_s`.
- **A running sandbox's disk snapshots in a tenth of a second, and restores as a new sandbox in a third of one.** A restore names the snapshot as `<sandbox>:<snapshot>`, and a name an earlier snapshot of the same sandbox used conflicts until that one is removed.

## Setting the adapter up on a hub's machine

Until the hub's settings name providers, its `providers.json` does, as `crates/hub/src/provider_set/mod.rs` says. With microsandbox installed by Homebrew:

```json
{
  "default": "microsandbox",
  "providers": [{
    "name": "microsandbox",
    "program": "/path/to/roundhouse-microsandbox",
    "args": ["--msb", "/opt/homebrew/opt/microsandbox/libexec/msb", "serve"]
  }]
}
```

A hub from a release needs no more: each sandbox fetches the Linux worker its hub's release published. A hub built from a checkout has none published, so its file also names the Linux worker of its own build, for the hub's processor, which the adapter writes into each sandbox: `"workers": [{"target": "aarch64-unknown-linux-gnu", "path": "/path/to/linux/roundhoused"}]`.

A worker of another build than the hub's fails the workspace's start, saying which build each is. In the sandbox, the worker's log is `/home/roundhouse/.roundhouse/worker.log`.

Where microsandbox's home, `~/.microsandbox`, is on an external drive, macOS asks whether "Roundhouse Hub" may open files on a removable volume, the first time the adapter of a hub run as a launch daemon opens the library's database there. Until someone at that Mac's screen answers, making a workspace waits, and fails after twenty minutes. `docs/decisions/hub-bundle-on-a-mac.md` has how the answer is kept across the hub's updates.
