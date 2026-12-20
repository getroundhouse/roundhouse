#!/usr/bin/env bash
# Prints `-p <name>` for every package the product ships: each app in `apps/`, and every workspace package one builds
# on outside its tests. A package only tests use, such as `test-hub`, a stand-in or a tool, isn't one, so with
# `CARGO_RESOLVER_FEATURE_UNIFICATION=selected` nothing turns on a `testing` feature for those that are. Needs `jq`.
#
# Cargo's `resolver.feature-unification = "package"` would build each package with only the features it asks for, so
# `cargo clippy --workspace` could take this script's place. It's unstable, and on the nightly in `rust-toolchain.toml`
# it fails to compile `tokio-macros`, with two copies of `proc_macro2` in one build. Replace this once it works.
#
#   CARGO_RESOLVER_FEATURE_UNIFICATION=selected cargo clippy $(tools/shipped-packages.sh) --locked -- -D warnings
set -euo pipefail
cd "$(dirname "$0")/.."

cargo metadata --format-version 1 --locked | jq -r '
  (.workspace_root + "/apps/") as $apps
  | .workspace_members as $members
  | (.packages | map({key: .id, value: .}) | from_entries) as $packages
  # What each package builds on outside its tests, of the workspace.
  | (.resolve.nodes
      | map({key: .id, value: [.deps[] | select(any(.dep_kinds[]; .kind != "dev")) | .pkg | select(IN($members[]))]})
      | from_entries) as $needs
  | def with_what_they_need:
      (. + [.[] | $needs[.][]] | unique) as $more
      | if ($more | length) == length then . else $more | with_what_they_need end;
  [$members[] | select($packages[.].manifest_path | startswith($apps))]
  | with_what_they_need
  | map("-p " + $packages[.].name)
  | sort
  | join(" ")'
