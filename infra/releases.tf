# B2_APPLICATION_KEY_ID and B2_APPLICATION_KEY come from the operator's environment.
# The writeKeys capability grants account access, so keep it out of the shared state.
provider "b2" {}

provider "bunnynet" {
  api_key = lookup(local.secrets, "bunnynet_api_key", null)
}

locals {
  b2_region  = "us-west-001"
  b2_s3_host = "s3.${local.b2_region}.backblazeb2.com"
}

resource "b2_bucket" "builds" {
  bucket_name = "getroundhouse-builds"
  bucket_type = "allPrivate"

  # The publisher chooses which objects to remove. An S3 delete hides the old version in B2.
  lifecycle_rules {
    file_name_prefix                                       = ""
    days_from_hiding_to_deleting                           = 1
    days_from_starting_to_canceling_unfinished_large_files = 1
  }

  lifecycle {
    prevent_destroy = true
  }
}

resource "b2_application_key" "cdn" {
  key_name     = "roundhouse-cdn"
  bucket_ids   = [b2_bucket.builds.bucket_id]
  capabilities = ["readFiles"]
}

# Without listBuckets, B2 can return AccessDenied for an unpublished feed.
# The publisher needs NoSuchKey to distinguish a first release from a failed read.
resource "b2_application_key" "publisher" {
  key_name     = "roundhouse-publisher"
  bucket_ids   = [b2_bucket.builds.bucket_id]
  capabilities = ["listBuckets", "listFiles", "readFiles", "writeFiles", "deleteFiles"]
}

# The publisher uploads directly to B2. Bunny can only fetch objects from this bucket.
resource "bunnynet_pullzone" "releases" {
  name = "getroundhouse-releases"

  origin {
    type             = "OriginUrl"
    url              = "https://${b2_bucket.builds.bucket_name}.${local.b2_s3_host}"
    verify_ssl       = true
    follow_redirects = false
  }

  s3_auth_enabled = true
  s3_auth_region  = local.b2_region
  s3_auth_key     = b2_application_key.cdn.application_key_id
  s3_auth_secret  = b2_application_key.cdn.application_key

  routing {
    tier = "Volume"
  }

  block_root_path     = true
  block_post_requests = true
  cache_errors        = false
  cache_stale         = []

  # Channels and their detached signatures change in place. Only versioned paths get a cache lifetime.
  cache_expiration_time = 0
}

resource "bunnynet_pullzone_edgerule" "versioned" {
  pullzone          = bunnynet_pullzone.releases.id
  priority          = 2
  description       = "Cache versioned downloads for one day"
  enabled           = true
  action            = "OverrideCacheTime"
  action_parameter1 = "86400"
  triggers = [{
    type       = "Url"
    match_type = "MatchAny"
    patterns = [
      "https://${aws_route53_record.releases.fqdn}/builds/*",
      "https://${aws_route53_record.releases.fqdn}/providers/*",
    ]
    parameter1 = null
    parameter2 = null
  }]
}

resource "bunnynet_pullzone_edgerule" "staging" {
  pullzone    = bunnynet_pullzone.releases.id
  priority    = 1
  description = "Keep publication recovery files off the CDN"
  enabled     = true
  action      = "BlockRequest"
  triggers = [{
    type       = "Url"
    match_type = "MatchAny"
    patterns   = ["*/staging/*"]
    parameter1 = null
    parameter2 = null
  }]
}

resource "aws_route53_record" "releases" {
  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "releases.${aws_route53_zone.getroundhouse.name}"
  type    = "CNAME"
  ttl     = 300
  records = ["${bunnynet_pullzone.releases.name}.${bunnynet_pullzone.releases.cdn_domain}"]
}

# Bunny verifies the CNAME before issuing the certificate.
resource "bunnynet_pullzone_hostname" "releases" {
  pullzone    = bunnynet_pullzone.releases.id
  name        = aws_route53_record.releases.fqdn
  tls_enabled = true
  force_ssl   = true
}
