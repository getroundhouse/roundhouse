provider "aws" {
  region = "us-east-2"

  # Only this account, so an apply under another profile stops before it changes anything.
  allowed_account_ids = ["752393545121"]
}

data "aws_region" "current" {}

# us-east-1, where Route 53 publishes its health checks' metrics, so an alarm on one, and the topic it emails through,
# have to be there too.
provider "aws" {
  alias  = "us_east_1"
  region = "us-east-1"

  allowed_account_ids = ["752393545121"]
}
