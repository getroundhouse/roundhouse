# The role agents on this project use AWS with. A workspace takes it through its hub's OIDC, so no machine it runs on
# holds an AWS key.
locals {
  hub_issuer = "oidc.${local.secrets["hub_address"]}"
}

# AWS reads the hub's certificate as this is made, so the hub's public address has to be on.
resource "aws_iam_openid_connect_provider" "hub" {
  url            = "https://${local.hub_issuer}"
  client_id_list = ["sts.amazonaws.com"]
}

resource "aws_iam_role" "agents" {
  name               = "agents"
  assume_role_policy = data.aws_iam_policy_document.agents_trust.json
}

data "aws_iam_policy_document" "agents_trust" {
  statement {
    # The hub tags each session with the IDs of its project and workspace.
    actions = ["sts:AssumeRoleWithWebIdentity", "sts:TagSession"]

    principals {
      type        = "Federated"
      identifiers = [aws_iam_openid_connect_provider.hub.arn]
    }

    condition {
      test     = "StringEquals"
      variable = "${local.hub_issuer}:aud"
      values   = ["sts.amazonaws.com"]
    }

    # This project's ID on the hub.
    condition {
      test     = "StringEquals"
      variable = "${local.hub_issuer}:sub"
      values   = ["project:4988040c-7a77-4604-b7a9-121f7bbb6c12"]
    }
  }
}

resource "aws_iam_role_policy" "agents" {
  name   = "read"
  role   = aws_iam_role.agents.id
  policy = data.aws_iam_policy_document.agents.json
}

# Any agent on the project can use this, whatever it has been reading, so it reaches no secret. Terraform's state holds
# every one, and reading the certificate function's settings gives its Let's Encrypt key.
data "aws_iam_policy_document" "agents" {
  # AWS doesn't limit most of these to a resource.
  statement {
    sid = "AlarmsAndMetrics"
    actions = [
      "cloudwatch:DescribeAlarmHistory",
      "cloudwatch:DescribeAlarms",
      "cloudwatch:GetMetricData",
      "cloudwatch:GetMetricStatistics",
      "cloudwatch:ListMetrics",
    ]
    resources = ["*"]
  }

  # These have hubs' IP addresses.
  statement {
    sid       = "CertificateFunctionLogs"
    actions   = ["logs:DescribeLogStreams", "logs:FilterLogEvents", "logs:GetLogEvents"]
    resources = ["${aws_cloudwatch_log_group.certificate_function.arn}:*"]
  }
}
