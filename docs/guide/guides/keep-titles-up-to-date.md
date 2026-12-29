---
published: false
---

# Keep workspace and chat titles up to date

Roundhouse names each workspace and chat from its first prompt. You can let those titles change as the work develops.

## Choose when titles change

Open **Settings**. Under **Hub settings**, choose **General** and find **Automatic titles**. The choice applies to every workspace on that hub.

- **First prompt only** is the default. Roundhouse gives each workspace and chat a title once.
- **Keep up to date** lets titles follow the work, starting with the next turn.

Going back to **First prompt only** leaves existing titles in place.

## What changes as you work

With **Keep up to date**, Roundhouse checks the chat title after each completed turn. If you ask the agent to fix sign-in and it finds that links expire too soon, “Fix sign-in” can become “Sign-in link expiry”. Running tests on the fix keeps that title. Moving on to a different task can change it to “Export CSV”.

If you start with a GitHub issue link, Roundhouse can use the issue’s headline for the first title. With other links, the title can become clearer once the agent has read the page.

The workspace title describes the work across chats. If the export chat starts another chat to test fields containing commas, that tab might say “CSV quoting tests” while the workspace keeps “Export CSV”. If you start importing files too, the workspace might become “Import and export CSV”.

The workspace title can take a little longer to catch up. Roundhouse groups changes to chat titles for 15 seconds and checks the workspace title at most once every two minutes.

## Keep a title you like

Right-click the workspace in the sidebar or the chat tab and choose **Rename…**. Save the title you want, even if it already says the right thing. That title stays as you set it. The other title can still change.

You can also choose [Regenerate title](../reference/workspaces.md#names-and-titles) to get a fresh workspace title. With **Keep up to date**, that title can change again.
