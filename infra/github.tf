# The repository's environments, and the secrets and variables its workflows read. Nothing here is set by hand: GitHub
# never shows a secret again, so a value set there is lost to everyone but GitHub. Signs in with GITHUB_TOKEN from the
# environment, as README.md says.
provider "github" {
  owner = "getroundhouse"
}

locals {
  repository = "roundhouse"

  # The secrets release.yml and testflight.yml read, whose header comments say what each is. Each one's value is
  # secrets.enc.yaml's key of the same name in lower case.
  release_secrets = toset([
    "APPLE_DEVELOPER_ID_P12",
    "APPLE_DEVELOPER_ID_P12_PASSWORD",
    "APPLE_API_KEY_P8",
    "APPLE_API_KEY_ID",
    "APPLE_API_ISSUER_ID",
    "FEED_SIGNING_KEY",
    "B2_RELEASES_KEY_ID",
    "B2_RELEASES_KEY",
    "IOS_TEAM_ID",
    "IOS_BUNDLE_ID",
    "IOS_TEAM_NAME",
    "IOS_API_KEY_P8",
    "IOS_API_KEY_ID",
    "IOS_API_ISSUER_ID",
  ])

  # The bridge release uses RELEASES_BUCKET. Only later versions publish to BUILDS_BUCKET.
  release_variables = {
    RELEASES_BUCKET      = "getroundhouse-releases"
    BUILDS_BUCKET        = b2_bucket.builds.bucket_name
    RELEASES_S3_ENDPOINT = "https://${local.b2_s3_host}"
    RELEASES_REGION      = local.b2_region
  }
}

# Only main's runs can enter any of them, so a workflow a pull request changes can't read their secrets, or take the
# role ci-image.tf gives the last.
resource "github_repository_environment" "main_only" {
  for_each = toset(["release", "github-pages", "roundhouse-bot", local.ci_image_environment])

  repository  = local.repository
  environment = each.key

  deployment_branch_policy {
    protected_branches     = false
    custom_branch_policies = true
  }
}

resource "github_repository_environment_deployment_policy" "main" {
  for_each = github_repository_environment.main_only

  repository     = local.repository
  environment    = each.value.environment
  branch_pattern = "main"
}

resource "github_actions_environment_secret" "release" {
  for_each = local.release_secrets

  repository  = local.repository
  environment = github_repository_environment.main_only["release"].environment
  secret_name = each.key
  value       = local.secrets[lower(each.key)]
}

resource "github_actions_environment_secret" "roundhouse_bot" {
  for_each = toset(["ROUNDHOUSE_BOT_CLIENT_ID", "ROUNDHOUSE_BOT_PRIVATE_KEY"])

  # Restrict the environment to main before putting the App's credentials in it.
  repository  = local.repository
  environment = github_repository_environment_deployment_policy.main["roundhouse-bot"].environment
  secret_name = each.key
  value       = local.secrets[lower(each.key)]
}

resource "github_actions_variable" "release" {
  for_each = local.release_variables

  repository    = local.repository
  variable_name = each.key
  value         = each.value
}

# The site's address, which isn't secret. site/README.md says why the deploy reads it from here.
resource "github_actions_environment_secret" "site_url" {
  repository  = local.repository
  environment = github_repository_environment.main_only["github-pages"].environment
  secret_name = "SITE_URL"
  value       = "https://${aws_route53_zone.getroundhouse.name}"
}

# The bridge still publishes with B2_RELEASES_KEY. Only the new publisher reads these bucket-scoped credentials.
resource "github_actions_environment_secret" "builds" {
  for_each = toset(["B2_BUILDS_KEY_ID", "B2_BUILDS_KEY"])

  repository  = local.repository
  environment = github_repository_environment_deployment_policy.main["release"].environment
  secret_name = each.key
  value = (
    each.key == "B2_BUILDS_KEY_ID"
    ? b2_application_key.publisher.application_key_id
    : b2_application_key.publisher.application_key
  )
}
