# Review a tool request

An agent can ask to change your [project’s image script](set-up-a-projects-providers.md) or [AWS role](give-agents-access-to-aws.md), or to turn on your [hub’s public address](../concepts/roundhouse-link.md). You can finish typing in the composer while the request waits. Pressing Enter there never approves it.

## Check the change

If you've scrolled away, choose **Review** to return to the request in the chat.

Read why the agent is asking, then what happens if you approve. Roundhouse writes everything on the card except the reason and the new value.

- **An image script** can run again on every rebuild. Check the project, machine provider and edits. Keep keys and logins out of it.
- **An AWS role** is for every agent in the project, except on Local while it’s set to use the machine’s AWS login. Check the account and what the role’s policies allow in IAM, since Roundhouse can’t see them.
- **The hub’s public address** is shared by every project on the hub.

## Answer once

**Deny** leaves the settings alone. Even in Full access, the agent needs your approval again for any other change.

If someone else changed the same setting while you were reviewing it, your approval saves nothing. The agent must read the setting and ask again. An image build that fails leaves the last working image in use.
