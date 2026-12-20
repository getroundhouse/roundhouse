# macOS permissions for hubs and local workers

**A separately signed worker in the hub's `Contents/Helpers` kept the same access as a worker running the hub executable.** On macOS 27.2.1 on Apple silicon, how the hub started determined which app needed the grant. [1Password can name a different program](1password.md) in its SSH prompt.

## Which app needs permission

| How the hub starts | Whose permissions cover the hub, worker and helper |
|---|---|
| The desktop app runs a copy of the whole hub bundle | The desktop app's, even after the desktop and hub exit |
| A [system LaunchDaemon](launchd.md) runs the extracted hub with `UserName` set to the same user | The hub bundle's, even after the hub exits |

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

## Checking a grant

Use disposable identifiers and compare access before and after granting it. Identical denials alone can't tell you whose permission macOS checked. A negative preflight can mean the app has never asked.

| Permission | Check in each process |
|---|---|
| Accessibility | Call `AXIsProcessTrusted()`. In English on macOS 27.2.1 the pane under Privacy & Security is **Device Control and Data Access**. The `Privacy_Accessibility` link opens it. |
| Screen Recording | Call `CGPreflightScreenCaptureAccess()`. Under **Screen & System Audio Recording**, allow screen recording. Audio alone doesn't test it. |
| Full Disk Access | Open `/Library/Application Support/com.apple.TCC` with `O_RDONLY` and `O_DIRECTORY` and close it without listing or reading anything. This returned `EPERM` before the grant and succeeded afterwards. |
| Files and Folders | Read a synthetic marker with Full Disk Access off. Record the name and permission in the prompt. macOS asked about a removable volume even for an external disk that `diskutil` called fixed media. |

**A preflight can leave the app out of System Settings.** If the test app is missing from Screen Recording, add the responsible app bundle there. [The desktop app](../../apps/desktop/src/permissions/system/mac.rs) calls `CGRequestScreenCaptureAccess()` when opening that pane. The [computer helper](../../crates/computer-helper/src/screen/macos.rs) checks Accessibility before creating a display.

### Reading TCC logs

1. Record the test PIDs and time interval. An administrator can filter `log show --info --style compact` to `process == "tccd"` and messages containing the disposable identifier.
2. Match `AUTHREQ_ATTRIBUTION` to `AUTHREQ_SUBJECT` by `msgID`. Check the caller and service to exclude unrelated requests such as signature checks by `syspolicyd`.
3. Compare the `responsible` identifier and `subject` with the actual access result. After an ancestor exits, the responsible PID can be the caller's while the identifier still names the ancestor.

## The hub bundle across updates

**Sign inside out and replace the bundle as a unit.** Sign the worker and helper, then the hub bundle, then the desktop app. Substituting a different valid ad hoc worker broke the hub's seal. The notarized stand-ins passed ticket validation and Gatekeeper assessment. The copied and tar-extracted hubs matched the originals, verified and ran.

| What to check in a packaged build | Why |
|---|---|
| Compare the hub in the app with its desktop copy and the extracted archive. Run `codesign --verify --deep --strict <bundle>` on each. | The worker runs from the copy or the extracted bundle. Extra `._` files can break the seal. See the [Mac packaging checks](../../tools/publish/src/package/mac.rs). |
| Check each executable's mode, identifier, hardened runtime and build version. Launch the packaged hub, worker and helper. | A valid signature alone doesn't establish which build of the worker shipped or whether it launches. |
| Check `minos` with `xcrun vtool -show-build` on each executable. | A notarized app with `LSMinimumSystemVersion` set to 13 failed to open on 27.2.1 when the compiler targeted 27.3. Compiling for 13 fixed it. |

**A file lock protects only one executable.** [Build cleanup](../../crates/process/src/unused_builds.rs) can remove the whole bundle as soon as it claims the old hub executable. Locking a separate worker executable allowed that claim. Adding the worker later in the list of programs leaves the same risk.

A [shared lock](../../crates/process/src/running_from.rs) on the same build's hub executable for the worker's lifetime blocks that claim. To check [desktop](../../crates/local-hub/src/old_copies/cleanup.rs) and [service](../../apps/daemon/src/service_builds.rs) cleanup, keep an old worker alive across an update. Once the build is old enough for cleanup, check that the worker can still launch its helper from that build.
