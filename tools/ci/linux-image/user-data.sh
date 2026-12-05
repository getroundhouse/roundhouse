#!/bin/bash
# RunsOn's image keeps SSH off, and Packer reaches the build VM over it.
systemctl unmask ssh.service || true
systemctl enable ssh.service || true
systemctl start ssh.service || true
