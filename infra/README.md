# Infrastructure

Terraform for Roundhouse's AWS account. It holds [RunsOn](https://runs-on.com)'s stack, which launches an EC2 instance for each CI job that names one of its runners, the bucket this root's state is kept in, and the key its secrets are encrypted with. Nothing applies it but a person, by hand.

**A new AWS resource goes in `us-west-2`,** near the relay and the gateway in Seattle. RunsOn and this root's state are in `us-east-2`, where the account started. Alarms on Route 53's health checks are in `us-east-1`, the only region that has their metrics.

[`github.tf`](github.tf) sets the repository's Actions environments, secrets and variables. None is set by hand in GitHub's settings, since GitHub never shows a secret again, so a value set there is lost to everyone but GitHub. Terraform generates the new publisher key. Other workflow secrets come from `secrets.enc.yaml` as described under [Secrets](#secrets).

Under **Settings → Actions → Policies**, allow `pull_request_target` only for `.github/workflows/renovate-refresh.yml`. GitHub blocks this event by default in public repositories. The Terraform provider has no resource for this policy. If the workflow moves, replace the exact path in the policy when the rename lands on `main`. Until the paths match, Renovate's manifests won't refresh.

`relay.tf` and `relay/` are the relay Roundhouse runs, on machines outside this account, which `relay/README.md` describes. `gateway.tf` and `gateway/` are the gateway that gives hubs public HTTPS names, which `gateway/README.md` describes. `certificate-function.tf` and `certificate-function/` are the function that gives hubs the DNS records and certificates for those names, which `certificate-function/README.md` describes.

| File | What it holds |
|---|---|
| `main.tf` | The backend, and the providers' versions |
| `aws.tf` | The AWS provider for each region, which refuses any other account |
| `runs-on.tf` | RunsOn's stack, and the VPC its runners start in |
| `state.tf` | The bucket this root's state is kept in |
| `ci-image.tf` | The role `.github/workflows/linux-image.yml` builds the runners' image with, and GitHub's OIDC provider it trusts |
| `agents.tf` | The role agents on this project use AWS with, and the hub whose OIDC it trusts |
| `quotas.tf` | Service Quotas' notice when a quota nears its limit, and the Region notifications are stored in |
| `secrets.tf` | The KMS key that encrypts `secrets.enc.yaml`, and the values Terraform reads from it |
| `vultr.tf` | The provider for the relay's and the gateway's machines, with the API key from `secrets.enc.yaml` |
| `releases.tf` | The private B2 bucket, its keys, Bunny CDN and the release hostname |
| `dns.tf` | The domain's DNS zone, which its registration names as its nameservers, and the site's records |
| `relay.tf` | The relay's machines, their firewall and their DNS records, their health checks and alarms, as `relay/README.md` says |
| `gateway.tf` | The gateway's machine, its firewall, health check and alarm, and the DNS zone for hubs' public names, as `gateway/README.md` says |
| `certificate-function.tf` | The function hubs call for their DNS records and certificates, its hostname, table, permissions and alarms, and the CAA records, as `certificate-function/README.md` says |
| `github.tf` | The repository's environments, which only `main` can enter, and their secrets and variables |
| `alerts.tf` | The topics alarms email the address alerts go to through, one in each region with alarms |
| `secrets.enc.yaml` | RunsOn's license key, the API key for the relay's and the gateway's machines, the address alerts go to, which is also the relay's Let's Encrypt contact, the public address of the hub `agents.tf` trusts, and the workflows' secrets, encrypted with SOPS |
| `.sops.yaml` | The key SOPS encrypts a new file with |
| `../.github/runs-on.yml` | The runners a job's label can name |

This root takes no variables: each value is in the file it configures.

Working on it needs Terraform 1.10 or later, SOPS 3.9 or later, the AWS CLI, and a GitHub token that can administer the repository, such as the GitHub CLI's.

## Runners

A job names a runner in its label, as in `runs-on: runs-on=${{ github.run_id }}/runner=arm64-16`, and the label can override the runner's settings, as in `/spot=false`. A job that caches runs `runs-on/action` first, so `actions/cache` reaches the stack's bucket rather than GitHub's. A run can save only to its own branch's cache, and reads `main`'s too, as on GitHub.

RunsOn reads `.github/runs-on.yml` only from `main`, since the repository is public, so a change to a runner reaches every job that names it once it merges, without a PR having run on it. To change a runner jobs use, add one under a new name, merge it, and move the jobs to it in another PR, whose CI runs on it. Delete the old one in a later PR, once no open branch names it: a PR whose base isn't `main` runs the workflows of its merge with that base, and a re-run runs the workflows of the run it repeats, so either can still ask for the old runner.

A runner says what it is, not what uses it, so nothing in `.github/runs-on.yml` points to a job or a setting. A setting that depends on the runner its job names says so where it's set, and the comment on the job points to it, as the test job's points to how many tests `.config/nextest.toml` runs at once. So a PR that moves a job to another runner finds, from the job, what depends on its runner.

`arm64-16` sets `spot: only`, so jobs wait for Spot capacity instead of starting on-demand. Neither the Spot circuit breaker nor reruns after an interruption fall back to on-demand. When the Spot quota stops a launch, RunsOn emails `alert_email` and jobs wait until Spot quota frees up, for up to the 24 hours GitHub lets a job queue. A runner without `spot: only` falls back to on-demand instead. To run CI without the stack, point each job's `runs-on` back at one of GitHub's runners, such as `ubuntu-26.04-arm`, and name its caches for that runner. The test job has fewer cores there, so see how long the tests take against the limit `.config/nextest.toml` sets, since the slowest may go over it.

## The runners' image

`.github/workflows/linux-image.yml` builds an image for the runners with Packer, from `tools/ci/linux-image/`. On RunsOn's `ubuntu26-full-arm64`, `tools/ci/warm-linux-image.sh` installs the OS packages and the versions of Rust, mold and Zig that CI pins. Each job installs anything missing or out of date on its runner.

`.github/runs-on.yml` names the image `ci-ubuntu26-arm64`, and the `arm64-16` runner starts from it. Of the images in the account that the name matches, RunsOn takes the one whose name sorts last, which is the newest, since each name ends in the time of its build. So a new image reaches every job as soon as it's built, and nothing tries it first.

**If jobs stop starting, or fail before their first step, after a build,** that build's image is one runners can't use. Deregister it and delete its snapshot, and the next job starts from the image before it:

```sh
aws ec2 describe-images --owners self --filters Name=tag:purpose,Values=ci-image \
  --query 'sort_by(Images, &Name)[].[ImageId, Name, BlockDeviceMappings[0].Ebs.SnapshotId]' --output text
aws ec2 deregister-image --image-id ami-…
aws ec2 delete-snapshot --snapshot-id snap-…
```

**If jobs fail on the image before it too,** the fault is in what the script installs, and every image holds it. Set the runner's `image` back to `ubuntu26-full-arm64` in `.github/runs-on.yml`, so that jobs install everything themselves. RunsOn reads that file from `main`, so the change's own checks still run on the image it replaces, and only the owner can merge it past them.

The workflow runs weekly, and when what the image holds changes on `main`. Each build starts from RunsOn's newest image, which brings a newer runner agent, and GitHub stops sending jobs to an agent over 30 days old. So an image nobody has rebuilt for a month stops the jobs that start from it. The workflow keeps the newest three images and deletes the rest.

Its job takes the `ci-image` role through GitHub's OIDC, so GitHub holds no AWS key. Only a job in the `ci-image` environment can take the role, and only `main`'s runs enter that. The role can launch the build's one kind of VM, and can change or delete only what a build made, which `ci-image.tf` tells by a tag.

To build an image by hand, with Packer installed and `AWS_PROFILE` naming a profile for the account:

```sh
packer init tools/ci/linux-image
packer build -var "commit=$(git rev-parse origin/main)" tools/ci/linux-image
```

The build's VM fetches that commit from GitHub, so it has to be pushed.

## Release downloads

[`releases.tf`](releases.tf) sets up `releases.getroundhouse.dev`. The release workflow writes to `BUILDS_BUCKET` with `B2_BUILDS_KEY_ID` and `B2_BUILDS_KEY` from the `release` environment. Terraform stores the generated keys in its protected state. Bunny gets a separate key that can only read files in this bucket.

Keep the original `getroundhouse-releases` bucket readable. Older installations use its final signed feeds, required intermediate updates and exact archives to reach a release that knows the new domain.

Before planning, set `B2_APPLICATION_KEY_ID` and `B2_APPLICATION_KEY` in the operator’s environment for the Backblaze account in `us-west-001`. Creating the bucket and keys needs the ability to manage both. Backblaze’s [writeKeys permission](https://www.backblaze.com/docs/cloud-storage-application-key-capabilities) grants full account access. Use a temporary provisioning key and revoke it after setup. Keep it out of GitHub and Terraform state.

Set the Bunny account API key as `bunnynet_api_key` in SOPS or supply `BUNNYNET_API_KEY` in the environment. The [provider](https://registry.terraform.io/providers/BunnyWay/bunnynet/latest/docs) requires an account key. Terraform creates the CNAME before Bunny requests a certificate. If validation fails while DNS propagates, check the CNAME and retry the apply.

The CNAME target combines the pull zone name with the provider’s `cdn_domain` suffix. Bunny numbers edge rules from one. Set each priority explicitly because the provider defaults to zero and treats the number Bunny assigns as an error.

After an infrastructure change, check a download through HTTPS without following redirects. Compare its length and checksum with the original. Check that anonymous access to B2 and requests to `/staging/` through Bunny fail. Confirm that replacing an app or provider selection and its signature under `/channels/` takes effect immediately. Only `/builds/` and `/providers/` have a one-day edge cache. B2 removes hidden versions and cancels unfinished uploads after one day. The publisher controls how long current files stay.

## Planning and applying

Set up [release credentials](#release-downloads), sign in to the AWS profile named by `AWS_PROFILE` and use a GitHub token that can administer the repository. Plan from this directory.

```sh
export GITHUB_TOKEN="$(gh auth token)"
terraform init
terraform plan
```

An apply changes the account, so it's for the owner, or for someone the owner asked. `terraform apply` shows the plan again before it changes anything. A plan saved with `-out` holds the secrets in plain text, so keep it out of the repository.

After a provider or module update, record both platforms' hashes, so a Mac and Linux agree on the lockfile:

```sh
terraform providers lock -platform=darwin_arm64 -platform=linux_amd64
```

## Secrets

`secrets.enc.yaml` holds secrets encrypted with SOPS, so only someone signed in to the account can read it. For a workflow secret supplied through SOPS, use its name in lower case, so `FEED_SIGNING_KEY` is `feed_signing_key`. A key file's text, a `.p8` or a PEM, goes in as a block, as in `apple_api_key_p8: |` followed by its lines indented, and every other value on one line, the `.p12`'s base64 included, since a block would add a newline to a password or an ID.

To add a secret a workflow reads, add its name to its environment's list in `github.tf`, and its value from this directory with SOPS, which opens an editor and encrypts what's saved. Commit the file, then plan and apply:

```sh
sops edit secrets.enc.yaml
```

To change a value, edit it the same way, and apply. A variable, whose value the logs show, is in `github.tf` itself.

### Roundhouse Bot

Roundhouse Bot is the repository's GitHub App for automation. Each workflow requests a short-lived installation token with the permissions it needs. The [refresh workflow](../.github/workflows/renovate-refresh.yml) uses **Contents** write access to commit checksums for agent packages and rustup installers to Renovate's branches. The same permission lets the bot request auto-merge for agent updates. With GitHub's built-in token, [the PR checks would wait for approval](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow#triggering-a-workflow-from-a-workflow).

The [private App](https://github.com/organizations/getroundhouse/settings/apps/roundhouse-bot) has webhooks off and is installed only on `getroundhouse/roundhouse`. Terraform restricts the `roundhouse-bot` environment to `main` before setting its secrets. [Renovate](../.github/renovate.json5) recognizes the bot's commits so it can still update those branches.

To rotate the key, generate a new one in the App's [key pairs](https://github.com/organizations/getroundhouse/settings/apps/roundhouse-bot/key_pairs). Use `sops edit secrets.enc.yaml` to replace `roundhouse_bot_private_key` with the whole PEM as a block. The `roundhouse_bot_client_id` stays the same. Plan and apply as above, then verify that a workflow can get a token before revoking the old key.

## Setting it up

A new account can run only 5 vCPUs of Spot instances and 5 of on-demand ones, which is less than one `arm64-16` runner. Quotas are raised by hand. When one passes 80% or 95%, `quotas.tf` has Service Quotas raise an AWS Health event, and AWS Health emails it to the account's root address. CI uses up to three of these runners in parallel for tests, lint and the shipping check. AWS counts terminated Spot instance requests against the quota for about a minute until its sweep closes them. Ask for 512 vCPUs on Spot (32 runners) to leave room for bursts, and 64 on-demand for any job that overrides `/spot=false`:

```sh
aws service-quotas request-service-quota-increase --region us-east-2 --service-code ec2 --quota-code L-34B43A08 --desired-value 512
aws service-quotas request-service-quota-increase --region us-east-2 --service-code ec2 --quota-code L-1216C47A --desired-value 64
```

The state bucket and the KMS key are in this root, so the first apply can't keep its state in the bucket, or read secrets the key hasn't encrypted yet. It makes only those two, with a local backend, in an uncommitted `backend_override.tf`:

```hcl
terraform {
  backend "local" {}
}
```

```sh
terraform init
terraform apply -target=aws_s3_bucket_versioning.state -target=aws_kms_alias.secrets
```

Then delete the override, move the state into the bucket, which `init` asks to do, and delete the local copies:

```sh
rm backend_override.tf
terraform init -migrate-state
rm terraform.tfstate terraform.tfstate.backup
```

Put the secrets in with SOPS, as "Secrets" says. The license key comes from [RunsOn's site](https://runs-on.com/pricing/):

```sh
sops edit secrets.enc.yaml
```

```yaml
runs_on_license_key: ...
alert_email: ...
```

Add `vultr_api_key` too, and a key for each secret `github.tf` names.

Set `enable_admin_routes` to `true` in `runs-on.tf`, which turns on RunsOn's setup page, and apply the rest:

```sh
terraform apply
```

The apply prints `runs_on_getting_started`, which links to the setup page. It creates RunsOn's GitHub App in the `getroundhouse` org, to install there. Confirm the email AWS sends to `alert_email`, so RunsOn's alerts reach it. Then set `enable_admin_routes` back to `false`, and apply again. To make the GitHub App again, turn it on for as long as that takes.

In a member account of an AWS Organization, AWS can refuse RunsOn's daily budget until the account that pays the bill has turned budgets on. The apply then fails only on the budget, after making everything else, and a later apply makes it. RunsOn's daily budget and cost reports read costs by the `runs-on-stack-name` tag. Turn it on under cost allocation tags in Billing, in the account that pays the bill, which for a member of an AWS Organization is its management account. Billing lists a key up to a day after the stack first uses it.
