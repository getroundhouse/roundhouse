# Where alarms send their email: the address alerts go to, which has to confirm the subscription from the email AWS
# sends it before any alarm reaches it.
resource "aws_sns_topic" "alerts" {
  provider = aws.us_east_1

  name = "roundhouse-alerts"
}

resource "aws_sns_topic_subscription" "alerts_email" {
  provider = aws.us_east_1

  topic_arn = aws_sns_topic.alerts.arn
  protocol  = "email"
  endpoint  = local.secrets["alert_email"]
}
