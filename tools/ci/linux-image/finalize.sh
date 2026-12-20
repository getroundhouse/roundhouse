#!/bin/bash
# Clears the build VM's own state from the image, so each runner started from it boots as a new machine. From RunsOn's
# guide to building an image on theirs, which says what theirs keeps.
set -euo pipefail

if grep -q '^rolaunch.service' <<< "$(systemctl list-unit-files rolaunch.service --no-legend)"; then
  # SSH can come up just before rolaunch records success: wait for it first.
  systemctl start rolaunch.service
  rm -f \
    /var/lib/rolaunch/instance-identity.json \
    /var/lib/rolaunch/runs-on-user-data.done \
    /var/lib/rolaunch/timings.json \
    /var/lib/rolaunch/user-data.sh
  truncate -s 0 /etc/machine-id
  rm -f /var/lib/dbus/machine-id
else
  cloud-init clean --logs
  rm -rf /var/lib/cloud/*
fi

# Ubuntu 26 full only: it configures the network without netplan, and the packages installed may have switched
# services back on that it keeps off at boot.
if [ -e /etc/systemd/network/10-runs-on-ec2.network ]; then
  rm -f /etc/netplan/*.yaml
  systemctl disable netavark-dhcp-proxy.service udisks2.service
  systemctl enable netavark-dhcp-proxy.socket
  rm -f \
    /etc/systemd/system/sysinit.target.wants/systemd-binfmt.service \
    /lib/systemd/system/sysinit.target.wants/systemd-binfmt.service \
    /usr/lib/systemd/system/sysinit.target.wants/systemd-binfmt.service
fi

rm -f /home/ubuntu/.ssh/authorized_keys /root/.ssh/authorized_keys
shred -u /etc/ssh/*_key /etc/ssh/*_key.pub
systemctl disable ssh.service ssh.socket || true

find /var/log/journal -mindepth 1 -delete || true
sync
