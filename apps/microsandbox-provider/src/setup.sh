#!/bin/sh
# Sets a stock image up for a workspace, as the provider makes its sandbox: the tools a worker needs, the user its
# agents run as, and the agents' command lines. Run as root, and safe to run again on a sandbox it set up before.
set -eu
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl git openssh-client procps sudo xz-utils > /dev/null

# Agents run as a user, since Claude Code won't skip its approvals as root. The user can be root when it asks, so a
# repository's scripts and its agents can install packages. The sandbox is what keeps them from the hub's machine.
id roundhouse > /dev/null 2>&1 || useradd --create-home --shell /bin/bash roundhouse
echo 'roundhouse ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/roundhouse
chmod 0440 /etc/sudoers.d/roundhouse
mkdir -p /opt/roundhouse

# The newest release of each agent's command line, into the user's ~/.local/bin.
su - roundhouse -c 'command -v ~/.local/bin/claude > /dev/null || curl -fsSL https://claude.ai/install.sh | bash'

# Code Mode needs its host beside the CLI. Keep the package together and link the CLI only once it's unpacked.
arch="$(uname -m)"
su - roundhouse -c "test -x ~/.local/bin/codex || {
    mkdir -p ~/.local/bin ~/.local/share/codex && cd ~/.local/share/codex &&
    curl -fsSL https://github.com/openai/codex/releases/latest/download/codex-package-$arch-unknown-linux-musl.tar.gz | tar -xz &&
    test -x bin/codex && test -x bin/codex-code-mode-host &&
    ln -s ../share/codex/bin/codex ~/.local/bin/codex
}"
