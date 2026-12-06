# The proposal tab

You read a proposal in the proposal tab, beside the chats. A comparison of options needs more room than the chat or the sidebar of changes has, and a card in the chat would share the main pane with the composer.

- **A workspace has one proposal tab, which shows one proposal at a time.** Opening another proposal shows it in the same tab, as the subagent tab does with subagents. The tab sits before the chats' tabs, just after the subagent tab when that's open, and `Ctrl-Tab` comes to it there.
- **The proposal tab covers the chat and its composer until you click a chat's tab.** `Cmd-W` closes it while it shows, and the File menu's Close Chat says Close Proposal Tab then. It closes too when the chat whose proposal it shows closes. Find isn't there while it shows, as `chats.md` says.
- **The tab opens by itself for a proposal the workspace hasn't shown yet, behind the chat you're in.** That puts a proposal a tab away without taking you from what you're doing. It doesn't open by itself over the proposal tab while you're looking at it, or while the tab holds an answer you haven't sent. Each proposal opens the tab by itself only once while the app runs, so one whose tab you closed stays closed. *Not built:* opening by itself only for a proposal still waiting for an answer, and a dot on the tab for one (#1454).
- **The tab is a page about one proposal, with a band along its top that names the chat it's from and the proposal's title.** Clicking the chat's name in the band shows that chat.
- **An outline of the proposal's parts runs down the left of the page, and pressing a part scrolls the page to it.** The parts are the context, then each question, its options and the agent's recommendation. The outline marks the part at the top of the page. With several questions, each question's options and recommendation are set in under it.
- **Each option is a card, with its letter, its label, the line that describes it, and its body.** The card of the option the agent recommends says `Recommended`.

  **A proposal in its tab, with the band, the outline, the context, the comparison and the first option.**

  ![A proposal in the proposal tab](../screens/proposal-tab.png)

- **What the agent wrote is drawn as a reply in the chat is, with its tables and code, and you can select and copy it.**
- **The page scrolls with the keys a chat does, and `Option-Up` and `Option-Down` step it to the part before and the part after.** With Shift, `Option-Up` and `Option-Down` move the end of what's selected to the start of that part.
- **A picture or a video the proposal points to in the workspace shows on its page, as the file was when the agent proposed.** The hub keeps a copy with the proposal, so the page shows the same on every client, however the file changes afterwards. A video plays on the page if it's a WebM.
- **A diagram the proposal draws in Mermaid shows on its page as a picture,** as one in a reply does.
