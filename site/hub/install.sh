#!/bin/sh
# Installs a hub on a machine of its own, a Mac or a Linux machine, as a service that starts at boot. It downloads the
# newest release's hub for this machine, checks that Roundhouse released it, and runs its `roundhouse hub install`,
# which takes an administrator, so `sudo` may ask for a password. What's typed after `sh -s --` goes to `hub install`.
# It asks nothing itself, so a script can run it with nobody at a terminal: as root, naming who the hub runs as, or as
# someone whose `sudo` asks for no password.
#
#   curl -fsSL https://getroundhouse.dev/hub/install.sh | sh
#   curl -fsSL https://getroundhouse.dev/hub/install.sh | sh -s -- --user agent
#
# Nothing is run before it's checked, and how depends on what the system ships with:
#
# - On Linux, the update feed's signature is checked against the key every app and hub checks it with, and the hub is
#   the archive the feed lists for its newest release, by its SHA-256. That takes OpenSSL 3.
# - On a Mac, whose own `openssl` can't read that key, `codesign` checks that what was downloaded is signed by the team
#   that signs every release, and that Apple notarized it.
set -eu

# Where releases are published and the key their update feed is signed with, as `crates/update-feed` holds them.
# `tools/package/test_hub_install.py` holds these to that.
releases=https://f001.backblazeb2.com/file/getroundhouse-releases
key=qF43VUP56iLRGkrpvzwDStkQtj+34JyWp5SgpUeisdc=
# The Apple Developer team that signs every release, which each one's signature names.
team=47CDA84P9C

die() {
  echo "error: $1" >&2
  exit 1
}

fetch() { # NAME FILE
  curl -fsS -o "$2" "$releases/$1" || die "couldn't download $releases/$1"
}

unpack() {
  tar -xzf "$work/hub.tar.gz" -C "$work/hub" || die "couldn't unpack what was downloaded"
}

# The file name and SHA-256 of the newest release's hub in the update feed on stdin, which is one line of JSON as
# `tools/package/publish.py` writes it. Fails where it lists none.
newest_hub() {
  awk '
    function newer(a, b,    i, x, y) {
      split(a, x, ".")
      split(b, y, ".")
      for (i = 1; i <= 3; i++) if (x[i] + 0 != y[i] + 0) return x[i] + 0 > y[i] + 0
      return 0
    }
    {
      count = split($0, releases, /[{]"PackageId":/)
      for (i = 2; i <= count; i++) {
        release = releases[i]
        if (!match(release, /"Version":"[0-9]+[.][0-9]+[.][0-9]+"/)) continue
        version = substr(release, RSTART + 11, RLENGTH - 12)
        if (!match(release, /"Hub":[{][^}]*[}]/)) continue
        hub = substr(release, RSTART, RLENGTH)
        if (!match(hub, /"FileName":"[A-Za-z0-9._-]+"/)) continue
        name = substr(hub, RSTART + 12, RLENGTH - 13)
        if (!match(hub, /"SHA256":"[0-9A-Fa-f]+"/) || RLENGTH != 75) continue
        sum = toupper(substr(hub, RSTART + 10, 64))
        if (found == "" || newer(version, newest)) {
          newest = version
          found = name " " sum
        }
      }
    }
    END {
      if (found == "") exit 1
      print found
    }'
}

# Leaves the hub's archive in $work as hub.tar.gz, having checked the update feed's signature and the archive against
# what the feed lists.
download_what_the_feed_lists() {
  command -v openssl > /dev/null || die "checking the download takes openssl, which isn't on the PATH"
  case "$(openssl version 2>&1)" in
    "OpenSSL "[3-9].* | "OpenSSL "[1-9][0-9].*) ;;
    *) die "checking the download takes OpenSSL 3 or newer, and this machine's is: $(openssl version 2>&1)" ;;
  esac
  feed=releases.$channel.json
  fetch "$feed" "$work/feed"
  fetch "$feed.sig" "$work/feed.sig"
  # The key as OpenSSL reads one: what says it's an Ed25519 public key, then the key.
  printf '%s\n' "-----BEGIN PUBLIC KEY-----" "MCowBQYDK2VwAyEA$key" "-----END PUBLIC KEY-----" > "$work/key.pem"
  openssl pkeyutl -verify -pubin -inkey "$work/key.pem" -rawin -in "$work/feed" -sigfile "$work/feed.sig" \
    > /dev/null 2>&1 \
    || die "the update feed at $releases/$feed isn't signed with Roundhouse's key, so nothing was installed. While a \
release is being published the feed and its signature can differ for a moment, so try once more"
  listed=$(newest_hub < "$work/feed") || die "the update feed at $releases/$feed lists no hub"
  fetch "${listed% *}" "$work/hub.tar.gz"
  sum=$(openssl dgst -sha256 -r "$work/hub.tar.gz") || die "couldn't read what was downloaded"
  [ "$(printf %s "${sum%% *}" | tr a-f A-F)" = "${listed#* }" ] \
    || die "${listed% *} isn't the file the update feed lists, so nothing was installed"
}

# Dies unless each part of the hub unpacked in $work/hub is signed by the releases' team and notarized. Whether one is
# notarized is asked of Apple, since only a bundle can carry the answer with it.
require_the_teams_signature() {
  for part in roundhouse "Roundhouse Hub.app"; do
    codesign --verify --strict --check-notarization -R="anchor apple generic \
and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
and certificate leaf[subject.OU] = \"$team\" and notarized" "$work/hub/$part" \
      || die "what was downloaded isn't signed by Roundhouse's team and notarized by Apple, so nothing was installed"
  done
}

main() {
  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") channel=macos-arm64 ;;
    "Linux x86_64") channel=linux-amd64 ;;
    "Linux aarch64" | "Linux arm64") channel=linux-arm64 ;;
    *) die "a hub runs on a Mac with Apple silicon, or on Linux on amd64 or ARM64, and this is $(uname -s) on \
$(uname -m)" ;;
  esac
  # Named, since a Mac's mktemp otherwise takes no notice of TMPDIR, which on a Mac ends in a slash.
  tmp=${TMPDIR:-/tmp}
  work=$(mktemp -d "${tmp%/}/roundhouse-hub.XXXXXX") || die "couldn't make a folder to download to"
  # dash removes the folder only where the script exits, not where a signal ends it, so those that would end it exit
  # instead.
  trap 'rm -rf "$work"' EXIT
  trap 'exit 1' HUP INT TERM
  mkdir "$work/hub"

  echo "downloading the hub for $channel"
  if [ "$channel" = macos-arm64 ]; then
    fetch "Roundhouse-$channel-hub.tar.gz" "$work/hub.tar.gz"
    unpack
    require_the_teams_signature
  else
    download_what_the_feed_lists
    unpack
  fi

  if [ "$(id -u)" -eq 0 ]; then
    "$work/hub/roundhouse" hub install "$@"
  else
    command -v sudo > /dev/null || die "installing a service takes an administrator. Run this as root"
    echo "installing it, which takes an administrator, so sudo may ask for your password"
    sudo "$work/hub/roundhouse" hub install "$@"
  fi
}

# Last and in braces, which the shell reads to the end before it runs any of, so a download of this that's cut short
# anywhere runs nothing.
{ main "$@"; }
