# Building a release

Run `cargo rh` from the repository root. It runs `roundhouse-publish` with a locked dependency graph. A builder needs the [build prerequisites](../../docs/reference/commands.md) and the full Git history. Desktop packaging uses the .NET 10 SDK and the Velopack tool pinned in [dotnet-tools.json](../package/dotnet-tools.json).

`cargo rh plan --version 0.1.42` prints the distributions for each target without building or publishing. Use `--target` to select one. The version counts commits. The build number orders builds by commit time, including across branches.

| Target | Build on | Package on | Separate archives |
|---|---|---|---|
| `macos-arm64` | Apple silicon | Apple silicon | Sealed hub and microsandbox provider |
| `linux-amd64`, `linux-arm64` | Ubuntu 22.04 on the target processor | Linux with binutils and squashfs-tools | Hub, sandbox worker and microsandbox provider |
| `win-amd64`, `win-arm64` | Windows on the target processor | Mac or Linux | None |

## Build and check

`cargo rh build DIR` prints the build stamp. It builds the worker separately so the hub's Cargo features stay out of sandboxes. It runs `roundhoused floors` on the builder and writes the worker protocol range and the oldest supported release to `DIR/floors.json`. Pass that file to `release merge --floors`. The signed feed still calls those fields `WorkerVersions` and `UpdatesFrom`.

`cargo rh smoke DIR --build STAMP --work WORK` runs the programs in an isolated home. On Linux it packs, extracts and runs the standalone hub and sandbox worker. Use `--from desktop` for the installed program directory, `--from archives` for `OUT/releases` or `--from providers` for the provider package directory. Use a fresh work directory for each run.

`cargo rh package --target TARGET --prebuilt DIR --out OUT` packages a clean build from the same commit. An explicit output directory keeps the previous full package for Velopack's delta. For local edits on a Mac or Linux, omit `--prebuilt DIR` and pass `--allow-dirty` to compile and package with one timestamp. On a Mac, `--sign -` signs ad hoc. Developer ID signing needs `--sign IDENTITY --notary-profile PROFILE` and optionally `--keychain PATH`. Opening a release app normally uses your installed hub and data.

Providers have a separate build and publication. Use `cargo rh build --providers DIR`, then `cargo rh package --target TARGET --providers DIR --out OUT`. The provider list reads `OUT/providers.json`. Each provider describes its protocol on its native machine.

## Publish a release

Run the prebuilt publisher with the same `--target`, `--version` and `--work` throughout. Only the steps that talk to the store need its credentials. Give the private key to the signing step alone.

1. `release prepare --store STORE` verifies the published feed and prints `new` or `published`. For a new release it downloads the previous full package so Velopack can make a delta. For an existing release skip to the check.
2. Run `package` with the work directory as `--out` and smoke test the programs on the target processor.
3. `release merge --floors FILE` checks the packages and upgrade path and writes all the target's metadata. It prints one path per line. Add `--sign` to sign those files with `FEED_SIGNING_KEY`. The default feed keeps the latest ten versions and any full packages required for intermediate upgrades.
4. `release upload --store STORE` verifies the signatures and publishes the downloads before the feed. It removes packages that left the feed and keeps the versioned archives.
5. `release check` checks what clients download from the app's update URL. Override it with `--url` for a local store.

The Mac and Windows AMD64 releases also update the feeds older clients read. Mac and Linux publish a signed record of the hub archive. On Linux that record also identifies the matching sandbox worker.

For providers run `providers read --store STORE` with the target and work directory. Then run `providers list --built FILE --sign`, `providers upload --store STORE` and `providers check` with the target, work directory and version. Omit `--sign` to check the list without keys. An empty result from `list` means there is nothing to publish for that target.

## Try a local release

This example uses the repository's throwaway key and a local directory. Run it on Apple silicon from a clean checkout. Never distribute a build that trusts the test key.

```sh
set -eu
scratch=$(mktemp -d)
export ROUNDHOUSE_UPDATE_KEY="$(cat crates/update-feed/fixture/throwaway-key.pub)"
cargo build --locked -p publish
rh=target/debug/roundhouse-publish
version="$("$rh" version)"
target=macos-arm64
build="$("$rh" build "$scratch/bins")"
work="$scratch/package"
store="$scratch/store"
mkdir "$store"
release_step() {
  step=$1
  shift
  "$rh" release "$step" --target "$target" --version "$version" --work "$work" "$@"
}
release_step prepare --store "$store"
"$rh" package --target "$target" --prebuilt "$scratch/bins" --out "$work" --sign -
"$rh" smoke --from archives "$work/releases" --build "$build" --work "$scratch/smoke"
FEED_SIGNING_KEY="$(cat crates/update-feed/fixture/throwaway-key.pem)" release_step merge --sign --floors "$scratch/bins/floors.json"
release_step upload --store "$store"
unset ROUNDHOUSE_UPDATE_KEY
```

Serve the store locally and run `release_step check --url http://127.0.0.1:PORT` in the same shell.
