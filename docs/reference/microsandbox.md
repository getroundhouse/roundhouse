# microsandbox

How microsandbox behaves under the provider on a Mac Studio with Apple silicon on macOS 27.2.1. Unless a version is named, these observations are from microsandbox 0.7.16 running as a launch daemon under a user who isn't an administrator. Library 0.8.3 ran Homebrew's `msb` 0.8.2. Library 0.8.4 ran the release's `msb` 0.8.4. Library 0.8.7 ran the release's `msb` 0.8.7 on another Mac, with macOS 27.3. `docs/decisions/microsandbox-provider.md` says why the provider embeds its library and how a sandbox's worker reaches the hub.

- **The library runs each VM in a separate process,** `msb machine`, which it finds from `MSB_PATH`, a path it's given in code, its configuration, or its home, `~/.microsandbox`, with `libkrunfw` beside it. Homebrew's `msb` is signed with `com.apple.security.hypervisor` and `com.apple.security.cs.disable-library-validation`, and the program calling the library needs neither.
- **The library refuses an `msb` newer than itself.** Library 0.7.16 with `msb` 0.8.2 fails to make a sandbox, with "no tested sandbox launch contract for runtime 0.8.2". Library 0.8.3 with the same `msb` makes, starts, stops and removes sandboxes. Homebrew updates `msb` by itself, so on a hub's machine that runs Homebrew's, the pair changes without the provider changing. The provider fetches the `msb` of its library's version instead, as "Setting the provider up on a hub's machine" says.
- **On macOS, the sandbox's Unix socket path must be shorter than 104 bytes.** Library 0.8.4 derives the path from `MSB_HOME`. For an isolated hub, choose a short directory before starting it. Moving the cache later can leave references to disk files at their old absolute paths.
- **Each of microsandbox's releases has one archive for each platform, which holds `msb` and its `libkrunfw` and nothing else.** For 0.8.4 they're about 35 MB each, for a Mac with Apple silicon and for Linux on both processors, and the release lists each one's SHA-256. The Mac's `msb` is signed ad hoc, with no hardened runtime, and with the same two entitlements as Homebrew's, so Apple wouldn't notarize it as it is. Its `libkrunfw` holds a Linux kernel, 6.12.118, which is under GPL-2.0. The signatures were read from the files, on Linux. The release's `msb` runs VMs under the provider on the Mac Studio: its hub, with provider 0.1.1971 and no `--msb`, made a new workspace's sandbox.
- **A sandbox outlives the program that made it.** `msb machine` leads its own process group, and a later program reconnects to the sandbox by name. With library 0.8.3, that holds for one made detached and for a stopped one started detached, through the hub and the provider's program being killed.
- **A sandbox keeps its ID across stops.** In library 0.8.4, `Sandbox::list_with` returns handles whose `id()` identifies the persisted sandbox within one backend database. Recreating the same name gives it a different ID. Calling `status()` on the old handle then returns `SandboxReplaced`. The ID says nothing about the worker.
- **A sandbox that `msb status` calls running can stop answering commands.** With 0.8.4, a sandbox whose `guest-state/heartbeat.json` had stopped changing still reported its worker's version. The command to fetch a new worker timed out, and even `msb ping` went unanswered. Check the heartbeat under `~/.microsandbox/sandboxes/<name>/` and the disk and network counters in `msb metrics <name>` before attributing an exec timeout to the download.
- **A graceful restart can leave a sandbox draining.** With 0.8.4, `msb restart` timed out waiting for that sandbox to power off. After `msb restart --force` it answered again and fetched the same worker. Forcing a restart ends every process in the sandbox and can lose writes that haven't reached disk. With 0.8.7, a sandbox that kept writing to its disk restarted without `--force` in 1.4 seconds.
- **A process run in a sandbox ends with the session that ran it,** unless it starts itself in a new session, as `roundhoused worker --detach` does.
- **A session stays open while anything holds its stdout or stderr,** after the process it ran has exited. So the worker `--detach` starts gives up both, and writes its log, and its stderr, to the file `--log` names.
- **A UDP port forwarded into a sandbox, with the builder's `port_udp`, is bound on the host's `127.0.0.1`,** and a QUIC connection the host opens to it is direct: 7 ms to connect, 0.4 ms pings, and about 68 MB/s each way, as #2451 found. UDP from the sandbox out to the host, to its gateway or `host.microsandbox.internal`, never arrives, since microsandbox relays a sandbox's outbound UDP in user space. So the worker advertises the host's end of the forwarded port, and the hub opens the direct path. With library 0.8.3, the hub's packets to a worker went to the forwarded port on `127.0.0.1` too.
- **Booting `ubuntu:24.04` takes about two seconds,** and setting it up with the provider's script about twenty. Writing a 64 MiB worker into a running sandbox took a tenth of a second. With library 0.8.3, making a sandbox and setting it up took about thirty seconds in all, and writing a 96 MiB worker into it about one.
- **A stopped sandbox keeps its disk, and starts again in under a second.** With library 0.8.3, the hub asked a workspace whose sandbox was stopped for its diff, and had the answer 0.8 s later, from a worker it started in the sandbox once the provider had started that.
- **A sandbox's root disk is 4 GB unless it's made with another size, and a larger disk takes no space on the host's drive until it's filled.** The disk is a sparse file in microsandbox's home. With library 0.8.3, a sandbox with a 100 GB disk was made no slower than one with 4 GB, and its file took 1 to 1.5 GB once the provider's script had set the sandbox up.
- **A sandbox's disk gives nothing back to the host until the sandbox is removed.** With `msb` 0.8.2, the disk's file grew by 3 GB as 3 GB of files were written in the sandbox, and stayed that size once they were deleted. `fstrim` in the sandbox fails with "the discard operation is not supported". With 0.8.7 the file also kept its size and `fstrim` failed, and `msb modify --compact` found nothing to compact.
- **A running sandbox's disk grows without a restart.** With `msb` 0.8.2, `msb modify --root-disk 100G` took a running sandbox's disk and its filesystem from 4 GB to 100 GB, with its files kept. The library's docs say a disk only grows.
- **A sandbox's memory grows only with a restart.** With `msb` 0.8.2, `msb modify --memory 8G` changed nothing on a running sandbox made with 4 GiB, and said `max_memory requires restart`. With `--restart`, the sandbox came back with 8 GiB and its disk as it was.
- **A stock `ubuntu:24.04` has `bash`, `ps` and glibc 2.39, but no `git`, `curl` or CA certificates.** The Linux worker from a release, built on Ubuntu 22.04, runs in it, needing only `libc`, `libm` and `libgcc_s`.
- **A running sandbox's disk snapshots in a tenth of a second, and restores as a new sandbox in a third of one.** A restore names the snapshot as `<sandbox>:<snapshot>`, and a name an earlier snapshot of the same sandbox used conflicts until that one is removed.
- **Deleting a base image leaves workspaces made from it running with their files intact.** With library 0.8.4 the provider takes a snapshot of a stopped sandbox's disk under the sandbox's name, then removes the sandbox. Each restore copies the disk into a new sandbox with the requested CPUs, memory, forwarded ports and labels. The library's source says it refuses to reuse a snapshot group name or remove a group while a restore reads it or another snapshot builds on it.

## Setting the provider up on a hub's machine

In **Settings**, open **Machine providers** on the hub and choose **Add provider**. The hub fetches Microsandbox for you.

The hub keeps connections in `hub.db`. On first use it imports `providers.json` if present, including launch arguments and worker paths. It leaves the file untouched and ignores later edits. A hub can start with this file to use Microsandbox by default.

```json
{
  "default": "microsandbox",
  "providers": [{
    "name": "microsandbox",
    "provider": "microsandbox",
    "args": ["serve"]
  }]
}
```

`provider` names the published provider. Microsandbox ships independently for Apple silicon and Linux on both processors. The hub checks its channel each time it starts the provider. It keeps the newest compatible program in `providers` in its data directory.

An older release on the selected channel leaves a newer compatible copy in place. If the hub can’t check, fetch or install an update, it can run the compatible copy it kept. It logs the reason as `provider.kept`.

The provider fetches `msb` and `libkrunfw` itself, from microsandbox's release of its library's version, and checks the archive against the SHA-256 `apps/microsandbox-provider/src/msb.rs` pins. It starts as the provider does, and making or starting a sandbox waits for it. The pair is kept in `roundhouse/<version>` in microsandbox's home, apart from the `msb` a person's own install keeps there, and another version's is removed once the new one is there. When the fetch fails, the hub's log has `msb.unfetched`, and the next sandbox made or started tries again. When the library went from 0.8.4 to 0.8.7, the provider fetched the new pair and removed the old. A sandbox running under 0.8.4 kept running and answered commands. A stopped sandbox started, and a base image made a new one. With `--msb /path/to/msb` before `serve`, the provider runs that `msb`, with the `libkrunfw` beside it, and fetches nothing, as one from Homebrew at `/opt/homebrew/opt/microsandbox/libexec/msb`. On a machine microsandbox releases no pair for, the library looks in microsandbox's home.

An entry can name a program in place of the published provider, with the same `args`, such as one built from a checkout: `"program": "/path/to/roundhouse-microsandbox"`. Nothing updates a program an entry names. One built before its hub can lack what the hub would ask of it, such as keeping base images, and the hub then goes without. So after the hub updates, build the program again from the hub's commit, and restart the hub.

Each sandbox fetches the Linux worker its hub's release published. For Linux AMD64 and ARM64, the signed `builds/<version>/<target>/hub.json` record lists a separate `Worker` archive. For builds in the original bucket, the hub reads `Roundhouse-<version>-<target>-hub.json`. The archive stays available after the release leaves the update feed.

The hub checks the signature, version and archive names and sends the provider the worker URL and SHA-256. The sandbox checks the download before replacing `/opt/roundhouse/roundhoused`. The archive contains only the worker and its built-in helpers so sandbox downloads exclude the hub and CLI.

Linux builds the same `roundhouse-worker` for local workspaces and sandboxes. The sandbox archive names it `roundhoused` because providers extract that filename and check that `--version` prints `roundhoused <version>`.

For a hub built from a checkout, include a matching worker for the hub's processor in the file before import. For example, on Apple silicon, add `"workers": [{"target": "aarch64-unknown-linux-gnu", "path": "/path/to/linux/roundhouse-worker"}]`.

A worker of another build than the hub's fails the workspace's start, saying which build each is. In the sandbox, the worker's log is `/home/roundhouse/.roundhouse/worker.log`.

Where microsandbox's home, `~/.microsandbox`, is on an external drive, macOS asks whether "Roundhouse Hub" may open files on a removable volume, the first time the provider of a hub run as a launch daemon opens the library's database there. Until someone at that Mac's screen answers, making a workspace waits, and fails after twenty minutes. `docs/decisions/hub-bundle-on-a-mac.md` has how the answer is kept across the hub's updates.
