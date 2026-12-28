# Workspaces use AWS through a role that trusts their hub

**Status:** Decided. Partly built.
**First recorded:** 2026-12-26.

Agents in any workspace can use the IAM role chosen for its project, on any machine. Neither the hub nor that machine stores a long-lived AWS key.

The hub is an OpenID Connect (OIDC) issuer. A person's AWS account has the hub as an identity provider, and a role whose trust policy names the project. The worker gets a short-lived token from the hub and exchanges it with AWS for credentials that last an hour. AWS checks the token against two public files at [the hub's public name](hub-public-name.md).

**Each project chooses its role,** as [each project has its own MCP connections](project-tool-servers.md). The hub signs no AWS token for a project without a role, and limits each token to the role chosen. Local uses the machine's AWS login until a person chooses projects' roles for it, [as with GitHub](local-project-github.md).

**An agent does the AWS setup,** with whatever the project already manages AWS with. A person approves turning on the hub's public name and choosing the role, like [other settings changes](agents-ask-to-change-hub-settings.md).

**The token suits other services too, though only AWS is offered.** Changing its form later would break roles people have made, so these are set from the start:

- **The subject is the project's ID alone.** Azure matches subjects exactly, so naming the workspace would need a new rule there for each one. The hub has a separate subject for itself.
- **The project's and workspace's IDs are also session tags,** so CloudTrail and IAM policies can see both. AWS refuses tagged tokens unless the trust policy allows `sts:TagSession`.

**Tokens are signed with RS256 and a 3072-bit RSA key.** RS256 is the one kind AWS, Google Cloud and Azure all document, and none documents a post-quantum one. A role doesn't name the key or its kind, so the hub can change both once AWS accepts better. The key is in a file only the hub's user can read, since a hub can run where there's no credential store.

Code and developer docs call this workload identity. The app and the guide name the service.

## Chosen over

- **IAM Roles Anywhere,** with the hub as a certificate authority. Nothing has to be public, and it already takes post-quantum certificates, but it works only with AWS.
- **Passing on the AWS login of the hub's machine.** Unattended agents stop when the person's sign-in expires.
- **The identity of the machine a workspace runs on,** such as an EC2 instance's role. Local and microsandbox workspaces have none.
- **Hosting the two files in a bucket or on the person's domain.** The person would have to publish them again whenever the hub's keys change.
- **A default role for the whole hub.** Every new project would get AWS access without anyone choosing it.
- **A CloudFormation form opened from Settings.** It makes the role outside a project's own AWS tools.

## What it costs

- **Agents are given the credentials.** Removing the role or archiving the workspace stops new ones, and those already issued last up to an hour.
- **Roles don't isolate projects.** [An agent can ask one in another project to act](agents-across-projects.md), and agents on Local can read the hub's signing key.
- **AWS access depends on Roundhouse's gateway and domain.** Roundhouse could impersonate a hub to AWS by getting a certificate for its name and publishing a different key.
- **A hub that loses its data directory needs its AWS setup made again,** since the key behind its public name is kept there.
