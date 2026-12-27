#!/usr/bin/env bash
# Installs CI's packages on Ubuntu. Jobs that need a smaller set pass it in LINUX_PACKAGES.
# apt checks every list against Ubuntu's signing key, so a mirror can't change what's installed.
set -euo pipefail
packages="${LINUX_PACKAGES:-$(tools/ci/linux-packages.sh)}"

# An image that already holds every package, as CI's image for RunsOn does, asks no mirror for anything.
installed() { [ "$(dpkg-query -W -f='${db:Status-Status}' "$1" 2> /dev/null)" = installed ]; }
missing=false
for package in $packages; do
  if ! installed "$package"; then missing=true; fi
done
if ! $missing; then exit 0; fi

# The fastest first. Since 26.04, arm64 is in the same archive as amd64, so each serves both.
fallbacks=(http://mirrors.ocf.berkeley.edu/ubuntu/ http://mirrors.edge.kernel.org/ubuntu/ https://mirrors.mit.edu/ubuntu/)

# Without `--error-on=any`, a list that can't be fetched is only a warning.
update() { sudo timeout "$1" apt-get update -qq --error-on=any; }

if ! update 60; then
  echo "::warning::Ubuntu's mirrors couldn't be reached, so packages come from ${fallbacks[*]}"
  for i in "${!fallbacks[@]}"; do
    printf '%s\tpriority:%d\n' "${fallbacks[$i]}" "$((i + 1))"
  done | sudo tee /etc/apt/fallback-mirrors.txt > /dev/null
  # Every package here is Ubuntu's, so the image's other sources go too, and none of them can fail this.
  sudo rm -f /etc/apt/sources.list /etc/apt/sources.list.d/*
  codename=$(sed -n 's/^VERSION_CODENAME=//p' /etc/os-release)
  sudo tee /etc/apt/sources.list.d/fallback.sources > /dev/null << EOF
Types: deb
URIs: mirror+file:/etc/apt/fallback-mirrors.txt
Suites: $codename $codename-updates $codename-backports $codename-security
Components: main restricted universe multiverse
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
EOF
  update 300
fi

xargs sudo apt-get install -y -qq <<< "$packages"
