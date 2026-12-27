# The function that gives hubs their DNS records and certificates, as certificate-function/README.md says. It's in
# us-east-1 since the topic alarms email through is there, and so is the part of Route 53 that changes records.

locals {
  # The build to run, which certificate-function/build.sh prints.
  certificate_function_version = "937e1c595064fae7f895af54a48e257e0432d8727908379a84cd439352aca18b"

  # Hubs of every version call it at this name.
  certificate_function_hostname = "link.${aws_route53_zone.getroundhouse.name}"

  lets_encrypt = "https://acme-v02.api.letsencrypt.org/directory"

  # Any hub's name, which is 52 characters.
  any_hub = "${join("", [for _ in range(52) : "?"])}.${local.public_domain}"
}

provider "acme" {
  server_url = local.lets_encrypt
}

# Builds by their hashes. Account-regional, as state.tf's bucket is.
resource "aws_s3_bucket" "functions" {
  provider = aws.us_east_1

  bucket           = "roundhouse-functions-752393545121-us-east-1-an"
  bucket_namespace = "account-regional"
}

resource "aws_lambda_function" "certificate" {
  provider = aws.us_east_1

  function_name = "certificate-function"
  description   = "Gives hubs the DNS records and certificates for their public addresses"
  role          = aws_iam_role.certificate_function.arn
  s3_bucket     = aws_s3_bucket.functions.id
  s3_key        = "certificate-function/${local.certificate_function_version}.zip"
  runtime       = "provided.al2023"
  architectures = ["arm64"]
  handler       = "bootstrap"
  # Lambda gives a function a share of a CPU by its memory.
  memory_size = 256
  # API Gateway stops waiting after 30.
  timeout = 29

  environment {
    variables = {
      DOMAIN  = local.public_domain
      GATEWAY = local.gateway_hostname
      ZONE    = aws_route53_zone.public.zone_id
      TABLE   = aws_dynamodb_table.hubs.name
      ACME_ACCOUNT = jsonencode({
        id        = acme_registration.hubs.registration_url
        directory = local.lets_encrypt
        # The PEM's own base64, as base64url without padding.
        key_pkcs8 = replace(replace(replace(
          tls_private_key.acme.private_key_pem_pkcs8, "/-----[A-Z ]+-----|\\s|=/", ""), "+", "-"), "/", "_",
        )
      })
    }
  }

  # Without Lambda's own line for each request.
  logging_config {
    log_group             = aws_cloudwatch_log_group.certificate_function.name
    log_format            = "JSON"
    application_log_level = "INFO"
    system_log_level      = "WARN"
  }

  depends_on = [aws_iam_role_policy.certificate_function]
}

# People are told what these hold, and that they're kept for 7 days.
resource "aws_cloudwatch_log_group" "certificate_function" {
  provider = aws.us_east_1

  name              = "/aws/lambda/certificate-function"
  retention_in_days = 7
}

# What the function remembers of each hub, and how many new ones each network has brought today.
resource "aws_dynamodb_table" "hubs" {
  provider = aws.us_east_1

  name                        = "hubs"
  billing_mode                = "PAY_PER_REQUEST"
  hash_key                    = "id"
  deletion_protection_enabled = true

  attribute {
    name = "id"
    type = "S"
  }

  ttl {
    attribute_name = "expires_at"
    enabled        = true
  }
}

resource "aws_iam_role" "certificate_function" {
  name               = "certificate-function"
  assume_role_policy = data.aws_iam_policy_document.certificate_function_trust.json
}

data "aws_iam_policy_document" "certificate_function_trust" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }
  }
}

resource "aws_iam_role_policy" "certificate_function" {
  name   = "run"
  role   = aws_iam_role.certificate_function.id
  policy = data.aws_iam_policy_document.certificate_function.json
}

data "aws_iam_policy_document" "certificate_function" {
  statement {
    sid       = "Log"
    actions   = ["logs:CreateLogStream", "logs:PutLogEvents"]
    resources = ["${aws_cloudwatch_log_group.certificate_function.arn}:*"]
  }

  statement {
    sid       = "RememberHubs"
    actions   = ["dynamodb:GetItem", "dynamodb:UpdateItem"]
    resources = [aws_dynamodb_table.hubs.arn]
  }

  statement {
    sid       = "ReadRecords"
    actions   = ["route53:ListResourceRecordSets"]
    resources = [aws_route53_zone.public.arn]
  }

  statement {
    sid       = "ReadChanges"
    actions   = ["route53:GetChange"]
    resources = ["arn:aws:route53:::change/*"]
  }

  # Only the three records a hub has, so not the gateway's address or the CAA records.
  statement {
    sid       = "ChangeHubsRecords"
    actions   = ["route53:ChangeResourceRecordSets"]
    resources = [aws_route53_zone.public.arn]

    condition {
      test     = "ForAllValues:StringLike"
      variable = "route53:ChangeResourceRecordSetsNormalizedRecordNames"
      # Route 53 writes a wildcard's asterisk as \052.
      values = ["\\052.${local.any_hub}", "_roundhouse.${local.any_hub}", "_acme-challenge.${local.any_hub}"]
    }

    condition {
      test     = "ForAllValues:StringEquals"
      variable = "route53:ChangeResourceRecordSetsRecordTypes"
      values   = ["CNAME", "TXT"]
    }
  }
}

# The account hubs' certificates are ordered with.
resource "tls_private_key" "acme" {
  algorithm   = "ECDSA"
  ecdsa_curve = "P256"
}

resource "acme_registration" "hubs" {
  account_key_pem = tls_private_key.acme.private_key_pem

  # Destroying it closes the account for good.
  lifecycle {
    prevent_destroy = true
  }
}

# Certificates only for hubs' wildcards, only from this account, and only by changing DNS. So someone who broke into the
# gateway couldn't get one for a hub's name by answering a challenge there.
resource "aws_route53_record" "public_caa" {
  zone_id = aws_route53_zone.public.zone_id
  name    = local.public_domain
  type    = "CAA"
  ttl     = 300
  records = [
    "0 issue \";\"",
    "0 issuewild \"letsencrypt.org; validationmethods=dns-01; accounturi=${acme_registration.hubs.registration_url}\"",
  ]
}

resource "aws_apigatewayv2_api" "certificate_function" {
  provider = aws.us_east_1

  name                         = "certificate-function"
  protocol_type                = "HTTP"
  ip_address_type              = "dualstack"
  disable_execute_api_endpoint = true
}

resource "aws_apigatewayv2_integration" "certificate_function" {
  provider = aws.us_east_1

  api_id                 = aws_apigatewayv2_api.certificate_function.id
  integration_type       = "AWS_PROXY"
  integration_uri        = aws_lambda_function.certificate.invoke_arn
  payload_format_version = "2.0"
}

# A change that hubs already out there couldn't follow gets another version beside this one.
resource "aws_apigatewayv2_route" "address" {
  provider = aws.us_east_1

  api_id    = aws_apigatewayv2_api.certificate_function.id
  route_key = "POST /v1/address"
  target    = "integrations/${aws_apigatewayv2_integration.certificate_function.id}"
}

resource "aws_apigatewayv2_stage" "certificate_function" {
  provider = aws.us_east_1

  api_id      = aws_apigatewayv2_api.certificate_function.id
  name        = "$default"
  auto_deploy = true

  # For everyone together, so a flood of requests can't run up a bill.
  default_route_settings {
    throttling_burst_limit = 20
    throttling_rate_limit  = 10
  }
}

resource "aws_lambda_permission" "certificate_function" {
  provider = aws.us_east_1

  function_name = aws_lambda_function.certificate.function_name
  action        = "lambda:InvokeFunction"
  principal     = "apigateway.amazonaws.com"
  source_arn    = "${aws_apigatewayv2_api.certificate_function.execution_arn}/*/*/v1/address"
}

resource "aws_acm_certificate" "certificate_function" {
  provider = aws.us_east_1

  domain_name       = local.certificate_function_hostname
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

resource "aws_route53_record" "certificate_function_validation" {
  for_each = {
    for option in aws_acm_certificate.certificate_function.domain_validation_options : option.domain_name => option
  }

  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = each.value.resource_record_name
  type    = each.value.resource_record_type
  ttl     = 300
  records = [each.value.resource_record_value]
}

resource "aws_acm_certificate_validation" "certificate_function" {
  provider = aws.us_east_1

  certificate_arn         = aws_acm_certificate.certificate_function.arn
  validation_record_fqdns = [for record in aws_route53_record.certificate_function_validation : record.fqdn]
}

resource "aws_apigatewayv2_domain_name" "certificate_function" {
  provider = aws.us_east_1

  domain_name = local.certificate_function_hostname

  domain_name_configuration {
    certificate_arn = aws_acm_certificate_validation.certificate_function.certificate_arn
    endpoint_type   = "REGIONAL"
    ip_address_type = "dualstack"
    security_policy = "TLS_1_2"
  }
}

resource "aws_apigatewayv2_api_mapping" "certificate_function" {
  provider = aws.us_east_1

  api_id      = aws_apigatewayv2_api.certificate_function.id
  domain_name = aws_apigatewayv2_domain_name.certificate_function.id
  stage       = aws_apigatewayv2_stage.certificate_function.id
}

resource "aws_route53_record" "certificate_function" {
  for_each = toset(["A", "AAAA"])

  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = local.certificate_function_hostname
  type    = each.key

  alias {
    name                   = aws_apigatewayv2_domain_name.certificate_function.domain_name_configuration[0].target_domain_name
    zone_id                = aws_apigatewayv2_domain_name.certificate_function.domain_name_configuration[0].hosted_zone_id
    evaluate_target_health = false
  }
}

resource "aws_cloudwatch_log_metric_filter" "new_certificates" {
  provider = aws.us_east_1

  name           = "new-certificates"
  log_group_name = aws_cloudwatch_log_group.certificate_function.name
  pattern        = "{ ($.event = \"certificate_function.issued\") && ($.fields.renewal IS FALSE) }"

  metric_transformation {
    namespace = "Roundhouse"
    name      = "NewCertificates"
    value     = "1"
  }
}

# Let's Encrypt gives the domain 50 a week, not counting renewals, and then new hubs can't turn their addresses on.
resource "aws_cloudwatch_metric_alarm" "new_certificates" {
  provider = aws.us_east_1

  alarm_name          = "Hubs are using up the week's new certificates"
  alarm_description   = "Let's Encrypt allows 50 new certificates in 7 days, as infra/certificate-function/README.md says"
  namespace           = aws_cloudwatch_log_metric_filter.new_certificates.metric_transformation[0].namespace
  metric_name         = aws_cloudwatch_log_metric_filter.new_certificates.metric_transformation[0].name
  statistic           = "Sum"
  period              = 7 * 24 * 60 * 60
  evaluation_periods  = 1
  comparison_operator = "GreaterThanOrEqualToThreshold"
  threshold           = 30
  treat_missing_data  = "notBreaching"
  alarm_actions       = [aws_sns_topic.alerts.arn]
  ok_actions          = [aws_sns_topic.alerts.arn]
}

# Counts the function's own failures and its crashes. A single one can be AWS or Let's Encrypt, and the hub tries again.
resource "aws_cloudwatch_metric_alarm" "certificate_function_failing" {
  provider = aws.us_east_1

  alarm_name          = "${local.certificate_function_hostname} is failing"
  alarm_description   = "Hubs' requests are failing, as infra/certificate-function/README.md says"
  namespace           = "AWS/ApiGateway"
  metric_name         = "5xx"
  dimensions          = { ApiId = aws_apigatewayv2_api.certificate_function.id }
  statistic           = "Sum"
  period              = 60 * 60
  evaluation_periods  = 1
  comparison_operator = "GreaterThanOrEqualToThreshold"
  threshold           = 5
  treat_missing_data  = "notBreaching"
  alarm_actions       = [aws_sns_topic.alerts.arn]
  ok_actions          = [aws_sns_topic.alerts.arn]
}
