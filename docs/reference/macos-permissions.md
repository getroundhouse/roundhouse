# macOS permissions for hubs and local workers

**A separately signed worker in the hub's `Contents/Helpers` kept the same access as a worker running the hub executable.** On macOS 27.2.1 on Apple silicon, how the hub started determined which app needed the grant. [1Password can name a different program](1password.md) in its SSH prompt.

## Which app needs permission

This table covers the permissions `tccd` checks, such as Full Disk Access. [Local Network](#local-network) follows other rules.

| How the hub starts | Whose permissions cover the hub, worker and helper |
|---|---|
| The desktop app runs a copy of the whole hub bundle | The desktop app's, even after the desktop and hub exit |
| A [system LaunchDaemon](launchd.md) runs the extracted hub with `UserName` set to the same user | The hub bundle's, even after the hub exits |

**A launcher nested in the desktop app shares two of its permissions.** On macOS 27.3.1, launchd started a launcher app from the desktop app's `Contents/Library/LoginItems`. The launcher started the hub and exited.

| Permission | App that needs it for the worker to have access |
|---|---|
| Full Disk Access, Screen Recording | The desktop app that contains the launcher |
| Accessibility | The launcher |

Screen Recording's prompt named the desktop app. Accessibility had no prompt, so the launcher had to be added by hand.

**macOS 27.3.1 didn't prompt any app we tried for Accessibility.** `AXIsProcessTrustedWithOptions` with its prompt option showed nothing for a throwaway app with a window, a background app or a program it ran, whether `open` or `launchd` started it. The subsystem `com.apple.accessibility.per-app-access` logged `display=noShow`, then `phase=recentlyDenied`. Nothing was added to the TCC database. `CGRequestPostEventAccess()`, reading another app's window and creating an event tap that can change events showed nothing either. The first two logged `phase=notEntitled`, for `com.apple.developer.assistive-technology`, which is for assistive apps.

**Checking lists the app to add.** After a process called `AXIsProcessTrusted()`, its app was under **Recently Requested** in the **+** menu of System & App Protection Override. For a program a launcher had started, that was the launcher. It didn't matter whether the hub's main program or its worker checked, or whether launchd ran the launcher in a login session or as a daemon with `UserName`. A process is recorded only the first time it checks, and older entries went away within hours, so a fresh process has to check for the app to be there. `defaults read com.apple.universalaccess axAuthWarnRecentlyDeniedApplications` prints the list, several seconds late.

**Adding an app offers all apps or chosen ones.** **Override System Protections** allows every app. **Choose Apps** allows the ones picked, each set to **Ask First** or **Always**. On macOS 27.3.1, reading Calculator's and Chess's windows with one chosen app gave:

| The app being controlled | From an ordinary app | From a program a launcher started |
|---|---|---|
| Always | Not tried | Allowed |
| Ask First | macOS asked | Refused, without asking |
| Not chosen | Refused, without asking | Refused, without asking |

For Ask First, macOS looked up the program itself, logged as `srcReason=notInTCC`. A program inside the launcher's bundle, signed with the launcher's identifier, was matched to the launcher's entry. Whether macOS then asks for it wasn't tried.

`AXIsProcessTrusted()` is true once any app is allowed. To check for every app, pass `kAXTrustedCheckTargetAllApplications` as the `kAXTrustedCheckOptionTargetBundleIdentifier` option, both new in macOS 27.3.

The grants held for old and new workers when the desktop app and hub were updated. Accessibility and Screen Recording reached only workers started after the grant. On macOS 27.3.1, Full Disk Access reached a hub that was already running, and the workers it started next, without anything being quit.

**Where the launcher sits in the app doesn't change which app this table names.** It matters for the [local network](#how-macos-matches-a-program-to-its-permission). `tccd` named the outermost app as the subject for launchers in `Contents/Library/LoginItems`, in `Contents/MacOS` and in a nested hub bundle's `Contents/Helpers`. The check was `kTCCServiceDeveloperTool`, which macOS makes as a program starts.

**The grants are independent.** Removing Full Disk Access from the desktop app took it away from workers it started. The service retained access. Neither the worker nor the separately signed helper it launched needed a separate grant.

**The current parent can be misleading.** With the [local provider's launch sequence](1password.md#macos), a short-lived launcher starts the worker in a new session and exits. The worker's parent is then `launchd` (PID 1) in both rows. That alone can't tell you which app to add in System Settings.

**The runtime bundle identifier can be missing.** In ad hoc stand-ins, `NSBundle.mainBundle.bundleIdentifier` gave the hub identifier for the combined executable and `nil` for a plain worker in `Contents/Helpers`. Both had a code signing identifier. The worker's bundle lookup doesn't tell you whose grant the privacy service (`tccd`) checks.

## Which grants survive a change of build and path

**The responsible app must still satisfy the code requirement macOS recorded.** macOS recorded a plain program by path in the [hub bundle experiments](../decisions/hub-bundle-on-a-mac.md). A signed bundle can move between build directories. The release ships `Roundhouse Hub.app` under the desktop app's `Contents/MacOS` and at the root of the hub archive. Both use `dev.getroundhouse.hub` and the entry point `Contents/MacOS/Roundhouse Hub`.

The table covers notarized stand-ins with disposable identifiers. Each role kept its signing identifier, Developer ID Application identity and designated requirement across builds. Only the first build of each series received grants.

- **Upgrade from a combined executable.** The worker moved to a plain executable in `Contents/Helpers`, then ran from a second split build in another directory.
- **Fresh install with a separate worker.** A different set of identifiers started with the separate worker and moved to the second split build.

| Permission | Desktop app starting a copied hub | System LaunchDaemon starting the hub from an extracted archive |
|---|---|---|
| Removable Volumes | One approval per series let the worker and helper read a marker on an external drive with Full Disk Access off. | No separate removable-volume grant tested. Full Disk Access would mask the result. |
| Full Disk Access | The desktop app, hub, worker and helper could open a protected directory. | The hub, worker and helper could open it. `tccd` allowed the hub. |
| Accessibility and Screen Recording | Both preflights passed in each process. | Both stayed off. `tccd` named the hub as the subject of both checks. Grant reuse for these permissions is unverified for services. |

The worker and helper kept access with the desktop app and hub running, after the desktop quit and after the hub exited. The service checks covered both a running hub and one that had exited. These were preflights and file operations. They didn't exercise UI automation, screen capture or the product updater.

### What ad hoc signatures can establish

**An unchanged desktop app lets you check attribution.** With a fixed desktop executable, `tccd` attributed the detached worker's and helper's preflights to the desktop even after it exited. With the worker running as a direct child of the hub, the Documents and removable-volume prompts named the desktop. Approval let both the worker and helper read synthetic files.

**An ad hoc rebuild can invalidate a grant.** Rebuilding the responsible program changed the code hash in its designated requirement. Even with the same identifier, `tccd` logged `Failed to match existing code requirement`. Compare `codesign -d -r- <bundle>` across builds before interpreting a lost grant.

## Local Network

How macOS decides whether a hub, its workers and the programs they start can reach other devices on the local network. Found on macOS 27.3.1 on Apple silicon, with throwaway apps signed with a Developer ID and not notarized.

A blocked connection fails with `no route to host`, `EHOSTUNREACH`. The internet still works.

### How macOS matches a program to its permission

**macOS saves the answer by signing identifier and enforces it by the Mach-O UUID of the responsible app's executable.** Each build has a new UUID. The responsible app is the one that started the hub, even after that app exits.

**macOS recognizes one build per identifier.** With several builds of an app on disk, such as Chrome for Testing, its cache held the UUIDs of only one. Keeping the old build doesn't keep its UUID allowed.

**It finds that build through LaunchServices.** An app nested in an installed app was found only in the outer app's `Contents/Library/LoginItems` or `Contents/Applications`. It wasn't found in `Contents/MacOS`, in `Contents/Helpers` or anywhere inside a second nested app, nor was a hub bundle under `~/Library/Application Support`. A launcher it couldn't find still prompted, with a filename and without its usage description. macOS cached its UUID once the person answered, and a worker kept its access when the desktop app was replaced. For a hub installed as a service, it saved the executable's full path with the answer.

### A worker that outlives a desktop update

**The worker loses the local network, though the desktop app stays allowed.** So do the programs it starts, such as a CLI installed with Homebrew. macOS shows no prompt. A worker started by the updated app connects to the same hosts.

1. The old desktop app exits. macOS still matches its UUID to the identifier and allows the traffic.
2. The new app is registered. `nehelper` removes the old UUID and caches the new one.
3. macOS keeps charging the old worker's traffic to the exited app's UUID. That matches no app, so the default rule for programs outside the system blocks it.

Quitting and reopening the same build changes nothing. Putting the old build back let its worker connect again.

### A hub that runs as a service

**A launch daemon with `UserName` needs the permission.** [Apple's technote](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy) exempts "any daemon started by `launchd`", but only one running as root was exempt.

| How the program ran | Local network |
|---|---|
| Launch daemon running as root | Allowed |
| Launch daemon with `UserName` set to an ordinary user | Blocked, with a prompt on the console |
| Ordinary user's process started by a root daemon, with the daemon still running or gone | Blocked |
| Over SSH, as an ordinary user or root | Allowed |

**An answer for one build of the service didn't cover the next.** Every build has its own folder, so its path and UUID both change. An installed hub had saved answers for three earlier builds and none for the running one, which macOS blocked. The prompt appears on the screen of the computer running the hub.

**A launcher at a fixed path kept one answer across updates of the service.** The launch daemon ran the launcher, which ran the hub that a file named and waited for it. One answer covered workers from each hub build, including after the old build was deleted, the hub crashed and an identical launcher was installed again. An answer about a removable volume held across an update too.

### Starting the hub from an app that doesn't change

**A small launcher app kept the permission across updates.** launchd started the launcher, which started the hub, which started the worker. macOS charged the hub and its workers to the launcher. The launcher was nested in the desktop app and its executable was the same in each release.

These kept their access when the desktop app was replaced:

- A worker from the old hub build, and one from the new.
- A worker whose launcher had exited, including a launcher that starts the hub and leaves.
- A worker whose hub build had been deleted.

**How the launcher was registered made no difference to this permission.** A property list in `~/Library/LaunchAgents` and `SMAppService.agent` behaved the same. The technote recommends `AssociatedBundleIdentifiers` for the first. Adding it didn't tie the permission back to the desktop app.

**A launcher with a new UUID blocks every running worker,** as a desktop update does now. Some were blocked at once and others within half a minute. Clean builds of the same source had the same UUID, as did signing them again. A small Rust launcher built in two folders had the same UUID too. Changing the crate's version, the compiler or the linker's output filename changed it. Build the launcher once and ship that file in every release.

**Give a trial's launcher a UUID that nothing else uses.** macOS looks for the app by UUID before it looks by process. The same launcher file, signed with a second identifier, was taken for the first one. Its prompts named the first app, which had been deleted, and left out the usage description. Changing the 16 bytes of `LC_UUID` before signing is enough. Never run the file in `tools/package/hub-launcher` under another identifier.

**The launcher is a separate app to macOS.** It asks for the permission once and has its own row under Privacy & Security > Local Network. The prompt uses its bundle's display name only if the bundle's file has the same name. Otherwise it shows the filename, as Finder does. `NSURLLocalizedNameKey` returns the name it will show.

### Checking it

- **Connect to a closed port on another device.** `Connection refused` means the traffic got there. The router, which was also the DNS server, was reachable without permission, so it can't show a block.
- **Use the program that failed or one you compile.** Apple's `/usr/bin/curl` connected from a blocked worker. `/usr/bin/python3`, which runs Xcode's Python, was blocked.
- **A program that exits at once is blocked without a prompt.** The technote lists this as a bug. It lets you test on a computer nobody is sitting at, but macOS still saves an unanswered entry for it.
- **Judge by the result and the logged UUID.** After the responsible app exits, `responsibility_get_pid_responsible_for_pid` returns the worker itself.

To see blocks, run `log show --last 5m --info --predicate 'process == "UserEventAgent" AND eventMessage CONTAINS "local network blocked"'`. Compare the UUID with `dwarfdump --uuid` on the installed app's executable. A PID that has exited is a worker that outlived its app.

## Checking a grant

Use disposable identifiers and compare access before and after granting it. Identical denials alone can't tell you whose permission macOS checked. A negative preflight can mean the app has never asked.

| Permission | Check in each process |
|---|---|
| Accessibility | Call `AXIsProcessTrusted()`. In English the pane under Privacy & Security is **Device Control and Data Access** on macOS 27.2.1 and **System & App Protection Override** on 27.3.1. The `Privacy_Accessibility` link opens it. The **Accessibility** pane on 27.3.1 is only for assistive apps. |
| Screen Recording | Call `CGPreflightScreenCaptureAccess()`. Under **Screen & System Audio Recording**, allow screen recording. Audio alone doesn't test it. |
| Full Disk Access | Open `/Library/Application Support/com.apple.TCC` with `O_RDONLY` and `O_DIRECTORY` and close it without listing or reading anything. This returned `EPERM` before the grant and succeeded afterwards. |
| Files and Folders | Read a synthetic marker with Full Disk Access off. Record the name and permission in the prompt. macOS asked about a removable volume even for an external disk that `diskutil` called fixed media. |

**Trying a protected folder didn't list an app under Full Disk Access.** On macOS 27.3.1, a new app was refused `~/Library/Safari`, `~/Library/Mail`, `~/Library/Messages` and the TCC folder, and got no row in the TCC database. It has to be added with **+**. `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles` opened the top of Privacy & Security, as it did with `com.apple.settings.PrivacySecurity.extension`. There's no link to Local Network. `Privacy_Accessibility` and `Privacy_Microphone` opened their own pages.

**A preflight can leave the app out of System Settings.** If the test app is missing from Screen Recording, add the responsible app bundle there. On a Mac that had run a hub as a service for weeks, the TCC database had no Screen Recording row for the hub or its launcher. Once the launcher was added there with **+**, `CGPreflightScreenCaptureAccess()` was true in a new worker process. [The desktop app](../../apps/desktop/src/permissions/system/mac.rs) calls `CGRequestScreenCaptureAccess()` when opening that pane. The [computer helper](../../crates/computer-helper/src/screen/macos.rs) checks Accessibility before creating a display.

**The hub checks with a new process each time.** It runs the worker program with [`check-permissions`](../../crates/macos-permissions/src/lib.rs), so macOS counts it as it does an agent and lists the app to add.

### Reading TCC logs

1. Record the test PIDs and time interval. An administrator can filter `log show --info --style compact` to `process == "tccd"` and messages containing the disposable identifier.
2. Match `AUTHREQ_ATTRIBUTION` to `AUTHREQ_SUBJECT` by `msgID`. Check the caller and service to exclude unrelated requests such as signature checks by `syspolicyd`.
3. Compare the `responsible` identifier and `subject` with the actual access result. After an ancestor exits, the responsible PID can be the caller's while the identifier still names the ancestor.

## The hub bundle across updates

**Sign inside out and replace the bundle as a unit.** Sign the worker and helper, then the hub bundle, then the desktop app. Substituting a different valid ad hoc worker broke the hub's seal. The notarized stand-ins passed ticket validation and Gatekeeper assessment. The copied and tar-extracted hubs matched the originals, verified and ran.

| What to check in a packaged build | Why |
|---|---|
| Compare the hub in the app with its desktop copy and the extracted archive. Run `codesign --verify --deep --strict <bundle>` on each. | The worker runs from the copy or the extracted bundle. Extra `._` files can break the seal. See the [Mac packaging checks](../../tools/publish/src/package/mac.rs). |
| Unpack the update package as the updater does and verify the app. | macOS takes every file in `Contents/MacOS` for a program, and keeps a text file's signature in extended attributes. A zip made with `ditto` carries those and the update package doesn't, so only the update fails. Put such files in `Contents/Resources`. |
| Check each executable's mode, identifier, hardened runtime and build version. Launch the packaged hub, worker and helper. | A valid signature alone doesn't establish which build of the worker shipped or whether it launches. |
| Check `minos` with `xcrun vtool -show-build` on each executable. | A notarized app with `LSMinimumSystemVersion` set to 13 failed to open on 27.2.1 when the compiler targeted 27.3. Compiling for 13 fixed it. |

**Deleting the app responsible for a running microVM can freeze it.** On macOS 27.2.1, two `msb` VMs kept their files on an external drive and the hub bundle that started them was deleted. `tccd` couldn't find the responsible executable and checked `msb` instead. One VM stopped responding minutes later. The other, reading the drive for the first time, never finished booting.

VMs whose bundle stayed in place kept working. Putting a deleted bundle back didn't free the blocked ones. With a launcher that started the hub, the VM stayed charged to the launcher after both had exited and the hub's bundle was gone. On a hub installed as a service, new VMs charged to its launcher started with their files on an external drive. Deleting the hub build that started such a VM is untested.

**A file lock protects only one executable.** [Build cleanup](../../crates/process/src/unused_builds.rs) can remove the whole bundle as soon as it claims the old hub executable. Locking a separate worker executable allowed that claim. Adding the worker later in the list of programs leaves the same risk.

A [shared lock](../../crates/process/src/running_from.rs) on the same build's hub executable for the worker's lifetime blocks that claim. To check [desktop](../../crates/local-hub/src/old_copies/cleanup.rs) and [service](../../apps/daemon/src/service_builds.rs) cleanup, keep an old worker alive across an update. Once the build is old enough for cleanup, check that the worker can still launch its helper from that build.
