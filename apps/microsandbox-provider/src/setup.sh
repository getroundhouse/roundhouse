#!/bin/sh
# Sets a stock image up for a workspace, as the provider makes its sandbox: the tools a worker needs and the user its
# agents run as. The worker installs the CLIs. Run as root, and safe to run again on a sandbox it set up before.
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
