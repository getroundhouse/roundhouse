# Keep workspace and chat titles up to date

Roundhouse names each workspace and chat from its first prompt unless the agent starting it supplies a title. You can let those titles change as the work develops.

## Choose when titles change

Open **Settings**. Under **Hub settings**, choose **General** and find **Automatic titles**. The choice applies to every workspace on that hub.

- **First prompt only** is the default. Roundhouse gives each workspace and chat a title once.
- **Keep up to date** lets titles follow the work, starting with the next turn.

Going back to **First prompt only** leaves existing titles in place.

![Automatic titles set to Keep up to date in Hub settings](../../spec/screens/settings-hub-title-updates.png)

## What changes as you work

With **Keep up to date**, Roundhouse checks the chat title after each successful turn that does more than compact the conversation. If you ask the agent to fix sign-in and it finds that links expire too soon, “Fix sign-in” can become “Sign-in link expiry”. Running tests on the fix can keep that title. Moving on to a different task can change it to “Export CSV”.

With either setting, Roundhouse can use a linked GitHub issue’s headline for the first title. With **Keep up to date**, a title based on any link can become clearer once the agent has read the page.

The workspace title describes the work across chats. If the export chat starts another chat to test fields containing commas, that tab might say “CSV quoting tests” while the workspace keeps “Export CSV”. If you start importing files too, the workspace might become “Import and export CSV”.

The workspace title can take a little longer to catch up. Roundhouse groups changes to chat titles for 15 seconds and checks the workspace title at most once every two minutes.

## Which model sees the work

Each check uses a separate model call and can count toward your usage. You can [choose the models at level 1](customize-model-levels.md).

**Both settings use the same first check when no title is supplied.** The first available level 1 model for the chat’s agent sees the opening prompt and its images. It gives the chat a title and saves a short summary. The same title can also name a new workspace. If there’s no matching model, Roundhouse keeps the first line. A chat started with only an image can stay untitled.

When [another chat supplies an initial title](../concepts/orchestration.md#name-delegated-work), Roundhouse skips the first model call. With **Keep up to date**, the first completed turn can update the supplied title and establish the summary. Later checks build on the latest summary.

- **Chat titles** use the first available model at level 1 for the agent that answered. It sees the chat’s latest summary and excerpts from up to five recent turns, including work from before you [switched agents](switch-agents.md#what-the-new-agent-sees). If there’s no matching model, the title stays as it is.
- **Workspace titles** use the first available model at level 1. That model can see generated titles, initial titles supplied by agents and which chats started others. It gets a chat’s current goal only if its agent wrote the latest summary and still handles that chat. It receives no chat transcript or titles you typed.

## Find out why a chat title stayed the same

Open [chat diagnostics](chat-diagnostics.md#look-beside-the-message) to see where the first title came from with either setting. **Chat title kept** means the model checked the title and kept it. If Roundhouse skipped the check, couldn’t use the reply or ignored it because the chat moved on, the line tells you why.

Open the line to see which model ran, which turns it used and the summary it saved for next time. The summary can change even when the title stays the same.

![A check kept the title “Sign-in links” and saved a new focus on testing expired links](../../spec/screens/diagnostics-title-open.png)

**Responsibility** describes what the chat is taking on. **Goal** shows the current outcome when it differs, and **Focus** names the step you’re on. **Prior summary** points to the event that supplied the previous summary. You can ask an agent to compare the two events in the timeline. **Copy details** includes the event numbers and leaves out titles and summaries.

When several chat titles change together, look for the workspace result in the chat whose title changed first. It appears once and shows how many chats and summaries the model considered, without showing the other chats’ titles or summaries.

## Keep a title you like

Right-click the workspace in the sidebar or the chat tab and choose **Rename…**. Save the title you want, even if it already says the right thing. That title stays as you set it. The other title can still change.

You can also choose [Regenerate title](../reference/workspaces.md#names-and-titles) to get a fresh workspace title. With **Keep up to date**, that title can change again.
