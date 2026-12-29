# Give agents access to AWS

Agents can assume an IAM role through OIDC, with no static credentials. Your hub is the identity provider, and you choose a role for each project that needs AWS.

## Set up

Choose **Set up with an agent** in the project's **Credentials** settings, under **AWS**. It drafts a prompt for you to finish. You can also ask in a chat:

```prompt
Set up AWS access for this project, with read access to CloudWatch logs and the staging S3 buckets.
```

It works in the project's infrastructure code, or uses the `aws` CLI if there isn't any. On **Local** it has your AWS login. Elsewhere it has none yet, so it writes the change for you to apply.

You approve two requests in the chat: turning on the hub's public address, and setting the project's role and region. You can also do both yourself in **Credentials**.

![A project’s AWS role in its Credentials settings](../../spec/screens/settings-project-aws.png)

## AWS resources

**An OIDC provider** in each AWS account. Turn on the hub's public address before creating it.

| | |
|---|---|
| **URL** | `https://oidc.HUB_ADDRESS` |
| **Audience** | `sts.amazonaws.com` |
| **Thumbprint** | Leave it out. AWS reads it from the hub |

**An IAM role** for the project, with this trust policy:

```json
{
  "Version": "2012-10-17",
  "Statement": [{
    "Effect": "Allow",
    "Principal": {
      "Federated": "arn:aws:iam::ACCOUNT_ID:oidc-provider/oidc.HUB_ADDRESS"
    },
    "Action": ["sts:AssumeRoleWithWebIdentity", "sts:TagSession"],
    "Condition": {
      "StringEquals": {
        "oidc.HUB_ADDRESS:aud": "sts.amazonaws.com",
        "oidc.HUB_ADDRESS:sub": "project:PROJECT_ID"
      }
    }
  }]
}
```

Copy this policy from the project's **Credentials** settings with `HUB_ADDRESS` and `PROJECT_ID` filled in. Agents get it from `get_project`.

To share a role between projects, list each one's `sub`. To trust every project on the hub, including new ones, match `project:*` with `StringLike`.

## Local

Workspaces on **Local** use the AWS login on the hub's machine. To use each project's role there instead, open **Settings → Machine providers → Local → Credentials** and choose **Project roles** for **AWS**. The change applies when workspaces start or restart.

Projects without a role keep the machine login. In a project with one, agents see only that role, so a profile from the machine, such as `--profile staging`, doesn't work.

![Local using each project’s AWS role](../../spec/screens/settings-local-project-roles.png)

## Security

- **Roles don't isolate projects.** An agent can ask one in another project to use its role, and agents on Local can read the hub's signing key. Scope each role to what you'd allow any agent on the hub.
- **Credentials last an hour** and renew automatically. Removing the role or archiving a workspace stops renewal, though a token already signed works for up to five minutes. To cut off credentials already issued, revoke the role's active sessions in IAM.
- **Sessions are tagged** with the IDs of the project and workspace, as `RoundhouseProject` and `RoundhouseWorkspace`. CloudTrail records both, and IAM policies can match them.
- **AWS reads only** the OIDC discovery document and public keys from the hub. Traffic passes through Roundhouse's gateway, which can't decrypt it.
- **Roundhouse controls the address's domain,** so it could impersonate a hub to AWS. That would take a new certificate, which public Certificate Transparency logs would show.

## Limitations

- **One role per project.** For other accounts, let it assume roles there.
- **Each hub is a separate OIDC provider,** so its roles don't work from another hub.
- **AWS's China regions aren't supported.**
- **Agents that use Amazon Bedrock for their model use this role for it,** so it has to allow that.
- **AWS keys that a shell profile exports** replace the role in terminals.
