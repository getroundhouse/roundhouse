# What .github/workflows/linux-image.yml builds the image of CI's RunsOn runners with: a role its job takes through
# GitHub's OIDC, so GitHub holds no AWS key. Only a job in the `ci-image` environment can take it, and only main's runs
# enter that, as github.tf says.
resource "aws_iam_openid_connect_provider" "github" {
  url            = "https://token.actions.githubusercontent.com"
  client_id_list = ["sts.amazonaws.com"]
}

data "aws_caller_identity" "current" {}

locals {
  ci_image_environment = "ci-image"

  # GitHub's token names the repository by the organization's ID and its own beside their names, since the repository
  # has GitHub's immutable subject claims on.
  github_subject = "repo:getroundhouse@354209264/${local.repository}@1448570175"

  # Each kind of thing a build makes or uses. An image and a snapshot have no account in their ARNs.
  ec2_owned    = "arn:aws:ec2:${data.aws_region.current.region}:${data.aws_caller_identity.current.account_id}"
  ec2_images   = "arn:aws:ec2:${data.aws_region.current.region}::image/*"
  ec2_snapshot = "arn:aws:ec2:${data.aws_region.current.region}::snapshot/*"
}

resource "aws_iam_role" "ci_image" {
  name               = "ci-image"
  assume_role_policy = data.aws_iam_policy_document.ci_image_trust.json
}

data "aws_iam_policy_document" "ci_image_trust" {
  statement {
    actions = ["sts:AssumeRoleWithWebIdentity"]

    principals {
      type        = "Federated"
      identifiers = [aws_iam_openid_connect_provider.github.arn]
    }

    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:aud"
      values   = ["sts.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:sub"
      values   = ["${local.github_subject}:environment:${local.ci_image_environment}"]
    }
  }
}

resource "aws_iam_role_policy" "ci_image" {
  name   = "build"
  role   = aws_iam_role.ci_image.id
  policy = data.aws_iam_policy_document.ci_image.json
}

# What Packer's amazon-ebs builder calls, and what the workflow's last step deletes. tools/ci/linux-image/image.pkr.hcl
# tags everything a build makes with `purpose`, as it's made. The role can change, stop and delete only what carries
# that tag, and can tag only what it's making or what already carries it, so none of it reaches a runner.
data "aws_iam_policy_document" "ci_image" {
  # AWS doesn't limit these to a resource.
  statement {
    sid = "Read"
    actions = [
      "ec2:DescribeImages",
      "ec2:DescribeInstances",
      "ec2:DescribeInstanceStatus",
      "ec2:DescribeRegions",
      "ec2:DescribeSecurityGroups",
      "ec2:DescribeSnapshots",
      "ec2:DescribeSubnets",
      "ec2:DescribeVolumes",
    ]
    resources = ["*"]
  }

  # The build VM: the template's instance type, tagged as a build's.
  statement {
    sid       = "Launch"
    actions   = ["ec2:RunInstances"]
    resources = ["${local.ec2_owned}:instance/*"]

    condition {
      test     = "StringEquals"
      variable = "aws:RequestTag/purpose"
      values   = ["ci-image"]
    }

    condition {
      test     = "StringEquals"
      variable = "ec2:InstanceType"
      values   = ["c8g.large"]
    }
  }

  # What the VM is launched with: any image, in the runners' subnets.
  statement {
    sid     = "LaunchWith"
    actions = ["ec2:RunInstances"]
    resources = concat(
      [
        local.ec2_images,
        "${local.ec2_owned}:key-pair/*",
        "${local.ec2_owned}:network-interface/*",
        "${local.ec2_owned}:security-group/*",
        "${local.ec2_owned}:volume/*",
      ],
      [for subnet in aws_subnet.runs_on : subnet.arn],
    )
  }

  # The key pair and security group Packer reaches the VM with, and the image and its snapshot.
  statement {
    sid     = "Make"
    actions = ["ec2:CreateImage", "ec2:CreateKeyPair", "ec2:CreateSecurityGroup"]
    resources = [
      local.ec2_images,
      local.ec2_snapshot,
      "${local.ec2_owned}:key-pair/*",
      "${local.ec2_owned}:security-group/*",
    ]

    condition {
      test     = "StringEquals"
      variable = "aws:RequestTag/purpose"
      values   = ["ci-image"]
    }
  }

  statement {
    sid       = "MakeInTheRunnersVpc"
    actions   = ["ec2:CreateSecurityGroup"]
    resources = [aws_vpc.runs_on.arn]
  }

  statement {
    sid       = "TagWhatItMakes"
    actions   = ["ec2:CreateTags"]
    resources = ["${local.ec2_owned}:*/*", local.ec2_images, local.ec2_snapshot]

    condition {
      test     = "StringEquals"
      variable = "ec2:CreateAction"
      values   = ["CreateImage", "CreateKeyPair", "CreateSecurityGroup", "RunInstances"]
    }
  }

  statement {
    sid = "ChangeWhatItMade"
    actions = [
      "ec2:AuthorizeSecurityGroupIngress",
      "ec2:CreateImage",
      "ec2:CreateTags",
      "ec2:DeleteKeyPair",
      "ec2:DeleteSecurityGroup",
      "ec2:DeleteSnapshot",
      "ec2:DeregisterImage",
      "ec2:StopInstances",
      "ec2:TerminateInstances",
    ]
    resources = ["${local.ec2_owned}:*/*", local.ec2_images, local.ec2_snapshot]

    condition {
      test     = "StringEquals"
      variable = "aws:ResourceTag/purpose"
      values   = ["ci-image"]
    }
  }

  # The rule that opens SSH to the build's address, which has no tag as it's made.
  statement {
    sid       = "OpenSsh"
    actions   = ["ec2:AuthorizeSecurityGroupIngress"]
    resources = ["${local.ec2_owned}:security-group-rule/*"]
  }
}
