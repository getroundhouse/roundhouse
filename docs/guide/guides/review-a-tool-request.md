---
published: false
---

# Review a tool request

An agent can propose a change to your [project’s image script](set-up-a-projects-providers.md) from an ordinary workspace. You can finish typing in the composer while the request waits. Pressing Enter there never approves it.

## Check the change

If you've scrolled away, choose **Review** to return to the request in the chat.

Check the hub, project and machine provider. Read why the agent wants the change, then check the edits to the script. The script can run again on every rebuild. Keep keys and logins out of the image.

## Answer once

**Save and rebuild** saves the script for future builds on this provider and starts a build now. **Deny** leaves the settings alone. Even in Full access, the agent needs your approval again for any other change.

If the project changed while you were reviewing it, the agent must read the latest settings and ask again. A build that fails leaves the last working image in use.
