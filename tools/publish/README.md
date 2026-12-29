# Building a release

Run `cargo rh` from the repository root. It runs `roundhouse-publish` with a locked dependency graph. Install the [build prerequisites](../../docs/reference/commands.md). Fetch the full Git history to version, build or package a release. Desktop packaging uses the .NET 10 SDK and the Velopack tool pinned in [dotnet-tools.json](../package/dotnet-tools.json).

`cargo rh plan --version 0.1.42` prints the distributions for each target without building or publishing. Use `--target` to select one and `--channel stable` to see its Stable app links. The default is Edge. The version counts commits. The build number orders builds by commit time, including across branches.

| Target | Build on | Package on | Separate archives |
|---|---|---|---|
| `macos-arm64` | Apple silicon | Apple silicon | Sealed hub and microsandbox provider |
| `linux-amd64`, `linux-arm64` | Ubuntu 22.04 on the target processor | Linux with binutils and squashfs-tools | Hub, sandbox worker and microsandbox provider |
| `win-amd64`, `win-arm64` | Windows on the target processor | Mac or Linux | None |

## Build and check

`cargo rh check` checks the native release profile in a dirty or shallow checkout. It runs Cargo separately for the worker, the desktop with the hub and CLI, the providers where supported, and the publisher. On Linux it also checks the sandbox worker’s dependencies. It uses a fixed stamp and skips linking the release executables, packaging and signing.

`cargo rh build DIR` prints the build stamp. It builds the worker separately so the hub's Cargo features stay out of sandboxes. It runs `roundhoused floors` on the builder and writes the worker protocol range and the oldest supported release to `DIR/floors.json`. Pass that file to `release merge --channel edge --floors`. The signed feed still calls those fields `WorkerVersions` and `UpdatesFrom`.

`cargo rh smoke DIR --build STAMP --work WORK` runs the programs in an isolated home. On Linux it packs, extracts and runs the standalone hub and sandbox worker. Use `--from desktop` for the installed program directory, `--from archives` for `OUT/releases` or `--from providers` for the provider package directory. Use a fresh work directory for each run. Windows runs the smoke check before packaging. The packager compares all four programs in the full update and portable ZIP byte for byte with that build.

`cargo rh package --target TARGET --prebuilt DIR --out OUT` packages a clean build from the same commit. An explicit output directory keeps the previous full package for Velopack's delta. For local edits on a Mac or Linux, omit `--prebuilt DIR` and pass `--allow-dirty` to compile and package with one timestamp. On a Mac, `--sign -` signs ad hoc. Developer ID signing needs `--sign IDENTITY --notary-profile PROFILE` and optionally `--keychain PATH`. Opening a release app normally uses your installed hub and data.

Providers have a separate build and publication. Use `cargo rh build --providers DIR`, then `cargo rh package --target TARGET --providers DIR --out OUT`. The provider list reads `OUT/providers.json`. Each provider describes its protocol on its native machine.

## Run one Edge target

In **Actions**, choose **Release · Apps · Edge** or **Release · Providers · Edge** with the target at the end of the name and select **Run workflow**. Choose `main` to publish to Edge or a different branch to rehearse. Each run builds and tests just that target. For example, to publish the Windows ARM64 app from the command line, run `gh workflow run release-app-win-arm64.yml --ref main`.

| Target | App | Providers |
|---|---|---|
| Linux AMD64 | [App](../../.github/workflows/release-app-linux-amd64.yml) | [Providers](../../.github/workflows/release-providers-linux-amd64.yml) |
| Linux ARM64 | [App](../../.github/workflows/release-app-linux-arm64.yml) | [Providers](../../.github/workflows/release-providers-linux-arm64.yml) |
| macOS ARM64 | [App](../../.github/workflows/release-app-macos-arm64.yml) | [Providers](../../.github/workflows/release-providers-macos-arm64.yml) |
| Windows AMD64 | [App](../../.github/workflows/release-app-win-amd64.yml) | — |
| Windows ARM64 | [App](../../.github/workflows/release-app-win-arm64.yml) | — |

[Release · Apps · Edge](../../.github/workflows/release.yml) runs all five app targets. [Release · Providers · Edge](../../.github/workflows/release-providers.yml) selects provider targets on pushes and runs all three on manual dispatch. Each workflow builds a Linux publisher for its targets to share. A target publishing on Linux builds the publisher from the same checkout if it runs alone or finishes before the shared tool is ready. The Mac app builds its native publisher.

**Only a push to `main` records verification for Stable.** To recover a failed push for Stable qualification, rerun the failed jobs in the app or provider workflow for that push. A manual run can repair Edge, but Stable still checks the original push.

## Publish a release

The [publisher setup](../../.github/actions/release-publisher/action.yml) configures the bucket, endpoint and region for Edge and Stable. All five Edge app targets [read the feed](../../.github/actions/release-app-prepare/action.yml) before packaging and [publish and verify](../../.github/actions/release-app-publish/action.yml) afterwards. On a Mac, the workflow signs, notarizes and tests a new package before signing the feed.

Run the prebuilt publisher with the same `--target`, `--version` and `--work` throughout. Only the steps that talk to the store need its credentials. Give the private key to the signing step alone.

1. `release prepare --channel edge --store STORE` verifies the published feed. For `new`, continue to packaging. For `built`, the build is in the bucket and publication stopped, so skip to step 3. For `published`, go straight to step 5.
2. Run `package` with the work directory as `--out` and smoke test the programs on the target processor. Velopack can make a delta from the previous full package that `prepare` downloaded.
3. `release merge --channel edge --floors FILE` checks the packages and upgrade path. It prints one path per file to sign. Add `--sign` to sign those files with `FEED_SIGNING_KEY`. A resumed release uses the floors in the signed manifest.
4. `release upload --channel edge --store STORE` verifies the signatures, stores the build, copies the downloads to their public names and publishes the signed channel.
5. `check-channel --channel edge` verifies the signed metadata and checks file sizes at the app’s update URL. Override it with `--url` for a local store.

## Promote an app build to Stable

[Release · Apps · Stable](../../.github/workflows/stable.yml) runs nightly at 09:37 UTC. A manual run on `main` uses the same checks. Only one promotion runs at a time. New builds still publish to Edge independently for each target.

1. `cargo rh promote prepare --from edge --to stable --hold --store STORE --work WORK` selects the newest version ahead of Stable with a full package on every live Edge feed. Empty output ends the run. Pass `--version VERSION` to inspect a particular release locally. Use a fresh directory. It holds the signed inputs and a `candidate.json` with both channels and the exact version.
2. `cargo rh qualify --version VERSION` finds the commit in a full checkout of `main` and reads GitHub Actions results with `gh`. Main CI and its required `checks` job must have passed on that commit. All five app publication jobs must have passed their public download checks. A missing, skipped or failed result stops promotion. Provider jobs and the advisory Windows suite are independent. The Actions summary links the runs and lists the results.
3. `promote merge --to stable --work WORK --version VERSION --sign` derives the feeds offline. Only this step needs `FEED_SIGNING_KEY`. Omit `--sign` to inspect the feeds locally. Each signed selection names the source and destination channels. It offers full packages for the candidate and required upgrades because a delta can depend on a skipped Edge build.
4. `promote upload --to stable --store STORE --work WORK --version VERSION` stages all feeds and verifies checksums for the selected packages, archives and installers before publishing the first target. It copies public downloads within the bucket and advances each feed separately.
5. `check-channel --channel stable --work WORK --version VERSION` checks the public feeds, signed metadata and download sizes. Omit `--target` to check every target. Use `--url URL` for a local server.

**Retention.** Omit `--hold` for read-only preparation. Without a hold, restart selection if Edge drops the candidate before staging. With `--hold`, the publisher protects the selected full packages and downloads under `staging/qualification/stable.json` while Edge advances. If qualification or signing fails, the workflow runs `promote unhold --to stable --store STORE --work WORK --version VERSION`. After signing, the hold survives interrupted uploads until `upload` or `resume` publishes all five feeds or a new held selection replaces it.

**Recovery.** If staging failed, retry the upload with the signed work directory. If publication stopped after staging, targets can temporarily offer different versions. Run `promote resume --to stable --store STORE --work WORK --version VERSION` with the same version and an empty directory, then run `check-channel --channel stable`. Recovery verifies the staged feeds and builds again and needs no private key.

## Release bucket layout

Run `cargo rh plan --version 0.1.42` to see the object keys for each target. A Linux ARM64 release with a delta uses these paths. Each signed JSON file has a detached `.sig` beside it.

```text
builds/0.1.42/linux-arm64/
  manifest.json
  full.nupkg
  delta.nupkg
  desktop.AppImage
  hub.json
  hub.tar.gz
  worker.tar.gz
channels/edge/linux-arm64.json
channels/edge/Roundhouse-linux-arm64.AppImage
channels/edge/Roundhouse-linux-arm64-hub.tar.gz
channels/edge/providers/linux-arm64.json
channels/providers/microsandbox/linux-arm64.json
providers/microsandbox/0.1.42/linux-arm64/provider.tar.gz
staging/
```

Mac and Windows builds include `portable.zip`. Windows also includes `setup.exe`. The signed build manifest records each object’s key, public filename, size and checksums. It also records the upgrade requirements and the previous version a delta needs.

Each signed app feed under `channels/edge/` or `channels/stable/` selects one version per target by manifest path and SHA-256. It includes the Velopack `Assets` list so an update check needs just this file and its signature. The publisher derives new entries and the signed hub record from the build manifest. Earlier entries come from the last verified channel. The provider list advances independently.

Clients use `https://releases.getroundhouse.dev`. They resolve signed filenames to versioned paths and keep the original basenames locally. The website and service installer use Stable. The desktop and service hub each default to Stable and can follow Edge independently. Published providers follow the channel of the hub that runs them.

The publisher stages each signed channel or provider list before replacing the public pair. If a job stops during replacement, the next job verifies the staged pair and finishes publishing it before reusing staging.

## Retries and retention

Only one job publishes to a target at a time. Retry with the same version and an empty work directory. Until the manifest is in place, a retry can replace unfinished uploads. Once it’s there, a retry verifies the stored files and finishes publication without rebuilding. If the previous release changed, the publisher leaves out a delta made against a different version.

For each target, the publisher keeps the newest ten releases by default. An older release required for an intermediate upgrade keeps its full package and versioned downloads. Pruning protects packages and versioned downloads in both live and staged feeds. If the other channel is partway through replacing a signature, the publisher skips deletion.

Older installations read `channels/current/`. Each target’s first Edge release also becomes its final update at that address. The publisher preserves the frozen feed’s packages and download links. The provider list starts from the last signed list at the old address and advances independently on Edge.

Signed build manifests, hub and worker archives and signed hub records stay available indefinitely. On Linux the hub record identifies the exact sandbox worker for that release.

## Publish providers

On pushes to main, `cargo rh providers changed` compares each target’s signed Edge version with the checkout. It needs full Git history and Cargo. It follows local build and runtime dependencies of the provider and publisher, including platform-specific dependencies. Shared inputs include the workspace manifest, lockfile, toolchain and packaging scripts. Missing or inconsistent metadata triggers a build. The result is a JSON array of target names, such as `["linux-arm64"]`. Each target tracks its workflow and the shared tools it uses. PR rehearsals and manual runs of **Release · Providers · Edge** build all three provider targets. Running one target directly bypasses the plan.

Each signed record in `channels/providers/NAME/TARGET.json` selects releases for Stable and optionally Edge. Each channel keeps one archive per protocol version. Older hubs still read the signed Edge list in `channels/edge/providers/TARGET.json`. Replacing an archive keeps copies referenced by Stable, Edge or the frozen list.

Use `--target TARGET --work WORK` with each command. Start with a fresh directory containing the package for Edge or an empty directory for promotion. Run `providers read --store STORE` first. It verifies the current selections and can finish an interrupted publication from staging.

- **Publish Edge.** Run `providers list --built FILE --sign`, `providers upload --store STORE` and `providers check`, each with `--version VERSION`. If `list` prints nothing, skip the upload. On a retry, `check` verifies the existing signed release. Empty output means a newer release superseded it. Omit `--sign` to inspect the files locally.
- **Promote Stable.** Add `--name NAME` to `providers qualify`, `providers promote --sign`, `providers advance --store STORE` and `providers verify`. Empty output from `promote` means Stable is current. Only the signing step needs `FEED_SIGNING_KEY`.

The first promotion creates the provider record from the signed Edge list. [Release · Providers · Stable](../../.github/workflows/stable-providers.yml) runs nightly at 09:27 UTC or on demand on `main`. It qualifies each provider target independently of app promotion. It checks main CI, the native packaged provider smoke test, Mac signing and notarization where applicable, and publication for the exact commit. It verifies archive checksums before promotion and checks the public downloads afterwards.

## Rehearse a release

After packaging into a fresh directory, run the same check as the ad hoc Mac build and the Linux and Windows PR jobs.

```sh
cargo rh release rehearse --channel edge --target TARGET --version "$(cargo rh version)" --work OUT --floors DIR/floors.json
```

Use the package directory for `OUT` and the native build directory for `DIR`. The publisher signs simulated earlier releases with a temporary key, starting with the release that connects Worker 6 to Worker 7. It checks the new package and writes unsigned metadata without contacting the store. [The update check](../update-steps/src/platforms.rs) verifies the actual published history separately.

## Try a local release

To test signing and uploading too, set `TEST_STORE` to a disposable local copy of a store signed with the repository's throwaway key. Its feed must include the Worker 6–7 release. Velopack also needs the newest full package. An empty store fails the upgrade check.

Run this example on Apple silicon from a clean checkout. Never distribute a build that trusts the test key.

```sh
set -eu
store="${TEST_STORE:?Set TEST_STORE to the local copy of the test store}"
scratch=$(mktemp -d)
export ROUNDHOUSE_UPDATE_KEY="$(cat crates/update-feed/fixture/throwaway-key.pub)"
cargo build --locked -p publish
rh=target/debug/roundhouse-publish
version="$("$rh" version)"
target=macos-arm64
build="$("$rh" build "$scratch/bins")"
work="$scratch/package"
release_step() {
  step=$1
  shift
  "$rh" release "$step" --channel edge --target "$target" --version "$version" --work "$work" "$@"
}
release_step prepare --store "$store"
"$rh" package --target "$target" --prebuilt "$scratch/bins" --out "$work" --sign -
"$rh" smoke --from archives "$work/releases" --build "$build" --work "$scratch/smoke"
FEED_SIGNING_KEY="$(cat crates/update-feed/fixture/throwaway-key.pem)" release_step merge --sign --floors "$scratch/bins/floors.json"
release_step upload --store "$store"
unset ROUNDHOUSE_UPDATE_KEY
```

Serve the store locally and run `"$rh" check-channel --channel edge --target "$target" --work "$work" --version "$version" --url http://127.0.0.1:PORT` in the same shell.

## Read a release report

On a push to `main`, each Edge workflow that runs targets saves `release-checks` before comparing sizes. Its `checks.json` records the commit, run attempt and targets whose publication jobs passed their public checks. Stable reads this artifact from the latest attempt of the corresponding app or provider run for that commit. For older releases, if GitHub lists no provider run for the commit, Stable checks the combined run in [release.yml](../../.github/workflows/release.yml). A provider run with missing checks fails qualification. GitHub keeps the artifact for 90 days.

Each workflow compares download and installed sizes by package and target against an earlier successful push to `main` in the same workflow. A dash means there is no measurement or comparison. The `release-report` artifact keeps the summary and `report.json` for 90 days.

The status table lists each target that ran. A PR checks test packages, including the Mac app signed ad hoc. On `main`, a retry can verify an existing release without building another package. A newer merge can supersede one target while the others publish.

Run `cargo rh sizes --target TARGET --version VERSION --work OUT` on the output of `package`. Add `--providers` for a provider package. Download size counts file bytes. Installed size sums regular file lengths in a portable app or archive, or the AppImage itself. It excludes symbolic links, Mac resource metadata, filesystem overhead, old versions and prerequisites. Setup and update packages show only their download size.

Run `cargo rh report --needs needs.json --out DIR` to reproduce the summary from the report job’s `needs` context. Add `--previous PATH` with the earlier `report.json` to compare sizes.
