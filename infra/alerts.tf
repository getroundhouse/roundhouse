# Where alarms send their email: the address alerts go to, which has to confirm each subscription from the email AWS
# sends it before any alarm reaches it. An alarm can use only a topic in its own region.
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

resource "aws_sns_topic" "alerts_us_west_2" {
  provider = aws.us_west_2

  name = "roundhouse-alerts"
}

resource "aws_sns_topic_subscription" "alerts_us_west_2_email" {
  provider = aws.us_west_2

  topic_arn = aws_sns_topic.alerts_us_west_2.arn
  protocol  = "email"
  endpoint  = local.secrets["alert_email"]
}
