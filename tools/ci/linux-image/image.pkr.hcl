# The image CI's RunsOn runners start from: RunsOn's Ubuntu image, with what tools/ci/warm-linux-image.sh installs.
# .github/workflows/linux-image.yml builds it, and infra/README.md says how to build one by hand.
packer {
  required_plugins {
    amazon = {
      source = "github.com/hashicorp/amazon"
      # The workflow pins the version it installs, where Renovate raises it.
      version = ">= 1.8.4"
    }
  }
}

variable "commit" {
  type        = string
  description = "The commit of this repository to warm the image from"
}

locals {
  region = "us-east-2"
}

# RunsOn's newest image, so each build also takes its newer runner agent, which GitHub stops sending jobs to after 30
# days. The same name .github/runs-on.yml's runners would otherwise start from.
data "amazon-ami" "runs_on" {
  region      = local.region
  owners      = ["135269210855"]
  most_recent = true

  filters = {
    name                = "runs-on-v2.2-ubuntu26-full-arm64-*"
    root-device-type    = "ebs"
    virtualization-type = "hvm"
  }
}

source "amazon-ebs" "ci" {
  region        = local.region
  source_ami    = data.amazon-ami.runs_on.id
  instance_type = "c8g.large"
  ami_name      = "roundhouse-ci-ubuntu26-arm64-${formatdate("YYYYMMDDhhmmss", timestamp())}"

  # One of the runners' subnets, which are public, with SSH open only to the address this runs from.
  subnet_filter {
    filters = {
      "tag:Name" = "runs-on-us-east-2a"
    }
  }
  associate_public_ip_address               = true
  temporary_security_group_source_public_ip = true

  ssh_username   = "ubuntu"
  user_data_file = "${path.root}/user-data.sh"

  # The workflow's role can change and delete only what carries `purpose`, as infra/ci-image.tf says.
  run_tags = {
    Name    = "roundhouse-ci-image-build"
    purpose = "ci-image"
  }
  tags = {
    purpose = "ci-image"
    commit  = var.commit
    base    = data.amazon-ami.runs_on.name
  }
}

build {
  sources = ["source.amazon-ebs.ci"]

  # As runner, the user a job runs as, since the Rust toolchain goes in its home.
  provisioner "shell" {
    inline = [
      "set -eu",
      "sudo -u runner -H git init --quiet /home/runner/warm",
      "sudo -u runner -H git -C /home/runner/warm fetch --quiet --depth 1 https://github.com/getroundhouse/roundhouse ${var.commit}",
      "sudo -u runner -H git -C /home/runner/warm checkout --quiet --detach FETCH_HEAD",
      "sudo -u runner -H /home/runner/warm/tools/ci/warm-linux-image.sh",
      "sudo rm -rf /home/runner/warm",
    ]
  }

  # Always last, since it clears the build VM's own state from the image.
  provisioner "shell" {
    execute_command = "sudo bash -c '{{ .Vars }} {{ .Path }}'"
    script          = "${path.root}/finalize.sh"
  }
}
