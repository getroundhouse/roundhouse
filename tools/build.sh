#!/usr/bin/env bash
# Builds the release binaries, stamped with the package version. The packaging scripts source this, so they
# build and stamp the same way. Needs `jq`.
#
#   tools/build.sh --package DIR        Build this commit, put the binaries and DIR/worker-versions.json in DIR, and
#                                       print the build. On a Mac, the library that pauses playback during dictation
#                                       goes beside them
#   tools/build.sh --providers DIR      Build the providers a release publishes, put them and DIR/providers.json in
#                                       DIR, and print the build. Apart from the binaries, so a release builds both at
#                                       once
#   tools/build.sh --allow-dirty ...    Either of them, with uncommitted changes in the build
#
# `crates/protocol/src/build.rs` says what the stamp is for.

BINARIES=(roundhouse-desktop roundhoused roundhouse-worker roundhouse)
# The library `/usr/bin/perl` loads to pause what's playing while dictating, which the app looks for beside its binary.
NOW_PLAYING=libroundhouse_now_playing.dylib
# The providers a release publishes apart from the hub, by the names they're listed under, where each runs.
# The one named N is the package N-provider, and its program is roundhouse-N. microsandbox runs VMs on Linux and on a
# Mac, and nowhere else.
PROVIDERS=()
case "$(uname -s)" in
  Linux | Darwin) PROVIDERS=(microsandbox) ;;
esac
# On Windows this runs in Git's bash.
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) EXE=.exe ;;
  *) EXE="" ;;
esac
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# A Mac's release ships the daemon as the program of this bundle, where `protocol::paths::DaemonFiles` looks for it.
HUB_PROGRAM="Roundhouse Hub"
HUB_BUNDLE="$HUB_PROGRAM.app"
WORKER_PROGRAM="Roundhouse Worker"

version() {
  [ "$(git -C "$ROOT" rev-parse --is-shallow-repository)" = false ] || {
    echo "error: this is a shallow clone, so its commits can't be counted for the version. Fetch the whole history" >&2
    return 1
  }
  echo "0.1.$(git -C "$ROOT" rev-list --count HEAD)"
}

# Sets BUILD and NUMBER, once, so everything built from this checkout says the same.
stamp() {
  local allow_dirty=$1 now
  BUILD="$(version)" || return 1
  # When the commit was made, since an older commit installed later mustn't replace a newer hub, whose database it
  # might not open. Not a count of commits, since counts disagree across branches.
  NUMBER="$(git -C "$ROOT" log -1 --format=%ct)"
  if [ -n "$(git -C "$ROOT" status --porcelain)" ]; then
    [ "$allow_dirty" = yes ] || {
      echo "error: this checkout has uncommitted changes. Commit them, or use --allow-dirty" >&2
      return 1
    }
    # One `date`, so the number and the suffix are the same second, in UTC.
    now="$(date -u '+%s %Y%m%d%H%M%S')"
    NUMBER="${now% *}"
    BUILD="$BUILD-dirty-${now#* }"
  fi
}

# `build.target-dir` or CARGO_TARGET_DIR can move it.
target_dir() {
  (cd "$ROOT" && cargo metadata --no-deps --format-version 1 --locked) | jq -r .target_directory
}

# Cargo keeps what it builds for a CARGO_BUILD_TARGET under the target's name.
build_release() {
  local dest=$1 target bin messages out_dir
  : "${BUILD:?stamp comes first}" "${NUMBER:?stamp comes first}"
  target="$(target_dir)${CARGO_BUILD_TARGET:+/$CARGO_BUILD_TARGET}"
  # Keep the desktop and hub's features out of the worker that also runs in Linux sandboxes.
  (cd "$ROOT" && CARGO_RESOLVER_FEATURE_UNIFICATION=selected ROUNDHOUSE_BUILD="$BUILD" ROUNDHOUSE_BUILD_NUMBER="$NUMBER" \
    cargo build --release --locked -p worker-app --bin roundhouse-worker) >&2
  # Cargo's messages, on stdout, say where each build script put what it made. What it reports goes to stderr.
  messages="$(cd "$ROOT" && CARGO_RESOLVER_FEATURE_UNIFICATION=selected ROUNDHOUSE_BUILD="$BUILD" ROUNDHOUSE_BUILD_NUMBER="$NUMBER" \
    cargo build --release --locked -p desktop -p daemon -p cli --bins --message-format=json-render-diagnostics)"
  mkdir -p "$dest"
  for bin in "${BINARIES[@]}"; do
    cp "$target/release/$bin$EXE" "$dest/$bin$EXE"
  done
  if [ "$(uname -s)" = Darwin ]; then
    out_dir="$(jq -r 'select(.reason == "build-script-executed" and (.package_id | contains("/crates/now-playing#")))
      | .out_dir' <<< "$messages")"
    [ -f "$out_dir/$NOW_PLAYING" ] || {
      echo "error: crates/now-playing/build.rs didn't make $NOW_PLAYING" >&2
      return 1
    }
    cp "$out_dir/$NOW_PLAYING" "$dest/$NOW_PLAYING"
  fi
}

# Builds the providers, stamped as the binaries are, puts each program in `dest`, and writes what each says it is to
# `dest/providers.json`, which is `[]` where none runs.
build_providers() {
  local dest=$1 target name said packages=()
  : "${BUILD:?stamp comes first}" "${NUMBER:?stamp comes first}"
  mkdir -p "$dest"
  for name in ${PROVIDERS[@]+"${PROVIDERS[@]}"}; do
    packages+=(-p "$name-provider")
  done
  if [ ${#packages[@]} -gt 0 ]; then
    # To stderr, since whatever calls this prints only the build.
    (cd "$ROOT" && CARGO_RESOLVER_FEATURE_UNIFICATION=selected ROUNDHOUSE_BUILD="$BUILD" ROUNDHOUSE_BUILD_NUMBER="$NUMBER" \
      cargo build --release --locked "${packages[@]}" --bins) >&2
    target="$(target_dir)${CARGO_BUILD_TARGET:+/$CARGO_BUILD_TARGET}"
  fi
  for name in ${PROVIDERS[@]+"${PROVIDERS[@]}"}; do
    cp "$target/release/roundhouse-$name$EXE" "$dest/roundhouse-$name$EXE"
    said="$("$dest/roundhouse-$name$EXE" describe)"
    [ "$(jq -r .name <<< "$said")" = "$name" ] || {
      echo "error: roundhouse-$name says it's \"$said\", not the provider named $name" >&2
      exit 1
    }
    echo "$said"
  done | jq -cs . > "$dest/providers.json"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -euo pipefail
  allow_dirty=no builds=binaries
  while [[ "${1:-}" == --* ]]; do
    case "$1" in
      --allow-dirty) allow_dirty=yes ;;
      --package) builds=binaries ;;
      --providers) builds=providers ;;
      *) echo "error: unknown option $1. See the top of this script" >&2; exit 1 ;;
    esac
    shift
  done
  [ $# -eq 1 ] || {
    echo "error: tools/build.sh [--allow-dirty] [--package | --providers] DIR. See the top of this script" >&2
    exit 1
  }
  stamp "$allow_dirty"
  # Cargo writes to stderr, so the build is all that's printed.
  if [ "$builds" = providers ]; then
    build_providers "$1"
  else
    build_release "$1"
    # Asked here, on the platform it was built for, since Windows and Linux releases are packaged on another runner.
    # *Unconfirmed:* that the daemon says it through a hidden command.
    "$1/roundhoused$EXE" worker-versions >"$1/worker-versions.json"
  fi
  echo "$BUILD"
fi
