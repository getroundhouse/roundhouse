#!/bin/bash
# Builds the certificate function for Lambda, uploads it, and prints the version to set in ../certificate-function.tf.
# With --no-upload it only builds.
set -euo pipefail

cd "$(dirname "$0")/../.."
target=aarch64-unknown-linux-musl
rustup target add "$target"

# Zig compiles the C in AWS-LC for Linux from a Mac too.
export CC_aarch64_unknown_linux_musl="$PWD/infra/certificate-function/zig-cc.sh"
export AR_aarch64_unknown_linux_musl="zig ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
export CARGO_RESOLVER_FEATURE_UNIFICATION=selected
export CARGO_PROFILE_RELEASE_STRIP=symbols
cargo build --release --locked -p certificate-function --target "$target"

out=target/certificate-function
rm -rf "$out"
mkdir -p "$out"
# Lambda runs the program with this name.
cp "target/$target/release/certificate-function" "$out/bootstrap"
(cd "$out" && zip -q -X function.zip bootstrap)
version="$(shasum -a 256 "$out/function.zip" | cut -d ' ' -f 1)"
echo "$out/function.zip is version $version"

if [[ "${1:-}" != --no-upload ]]; then
  aws s3 cp "$out/function.zip" "s3://roundhouse-functions-752393545121-us-east-1-an/certificate-function/$version.zip"
fi
