# AWS

How AWS's tools find credentials, and how AWS exchanges a hub's token for them. [Workspaces use AWS through a role that trusts their hub](../decisions/aws-trusts-the-hub.md) says why Roundhouse does it this way.

## Where a tool finds credentials

The AWS CLI and SDKs [try a list of sources in turn](https://docs.aws.amazon.com/sdkref/latest/guide/standardized-credentials.html) and stop at the first that has any. Each has its own order, and [checks `credential_process` only after several others](https://docs.aws.amazon.com/sdkref/latest/guide/feature-process-credentials.html), such as keys in the environment. So a worker that gives a process the project's role also hides the machine's keys, profile and credentials file from it.

With no valid credentials, an SDK goes on to [the role of the EC2 instance it's on](https://docs.aws.amazon.com/sdkref/latest/guide/feature-imds-credentials.html). `AWS_EC2_METADATA_DISABLED=true` stops that.

`AWS_REGION` and `AWS_DEFAULT_REGION` win over the config file's region.

## `credential_process`

[A profile can name a command](https://docs.aws.amazon.com/sdkref/latest/guide/feature-process-credentials.html) that prints credentials. Every AWS SDK and the CLI support it.

| | |
|---|---|
| Path | Only `A-Z a-z 0-9 - _ . / \` and spaces, and the drive's colon on Windows. No variables and no `~` for the home folder |
| Spaces | A path or argument that has one goes in double quotes |
| Output | JSON on stdout with `Version` 1, `AccessKeyId`, `SecretAccessKey`, `SessionToken` and `Expiration` |
| Failure | A non-zero exit. The CLI and boto3 show what the command wrote to stderr, and others can log it, so it can't have a secret in it |
| Caching | None by the tools. Every run of the CLI runs the command |
| Renewal | Before `Expiration`. [botocore](https://github.com/boto/botocore/blob/develop/botocore/credentials.py) starts trying 15 minutes before |
| Time limit | [One minute in the SDK for Go](https://pkg.go.dev/github.com/aws/aws-sdk-go-v2/credentials/processcreds). botocore has none |

The first version of the SDK for Go and the second for JavaScript read the config file only when `AWS_SDK_LOAD_CONFIG` is set.

## Exchanging a token

[`AssumeRoleWithWebIdentity`](https://docs.aws.amazon.com/STS/latest/APIReference/API_AssumeRoleWithWebIdentity.html) needs no AWS credentials. The request is a form, and the answer is XML.

- **The token can name the session and limit how long it lasts.** The request can then leave out `RoleSessionName`. AWS uses the lower of the token's duration and the request's, which is an hour when it names none.
- **The token can limit the roles it works for,** with the `https://aws.amazon.com/roles` claim. Any other role is refused as `InvalidIdentityToken`.
- **[Session tags](https://docs.aws.amazon.com/IAM/latest/UserGuide/id_session-tags.html) need `sts:TagSession` in the trust policy.** Without it, AWS refuses the whole exchange.
- **`AccessDenied` doesn't say what was wrong.** A trust policy that names another project, one without `sts:TagSession` and a role that doesn't exist get the same answer.
- **`InvalidIdentityToken` covers a missing identity provider and one without the token's audience,** in the same words. The words differ when AWS couldn't read the provider's keys.
- **Each region has an endpoint,** `sts.REGION.amazonaws.com`, and those in China are on another domain. [AWS recommends them](https://docs.aws.amazon.com/IAM/latest/UserGuide/id_credentials_temp_enable-regions.html) over the global one, whose sessions don't work in regions an account has to turn on.
