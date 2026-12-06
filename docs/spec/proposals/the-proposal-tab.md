# The proposal tab

You read a proposal in the proposal tab, beside the chats' tabs. A comparison of options needs more room than the chat or the sidebar of changes has, and a card in the chat would share the main pane with the composer.

- **A workspace has one proposal tab, which shows one proposal at a time.** Opening another proposal, with the Open button on its line in the chat, shows it in the same tab, as the subagent tab does with subagents. The tab sits at the left of the tabs, after the file tab and the subagent tab when they're open. `Ctrl-Tab`, which steps through the tabs, reaches it in that order.
- **The proposal tab covers the chat and its composer until you click a chat's tab.** `Cmd-W` closes it while it shows, and the File menu's Close Chat says Close Proposal Tab then. It closes too when the chat whose proposal it shows closes. Find can't be opened while it shows, as `chats.md` says.
- **The tab opens by itself for a proposal the workspace hasn't shown yet, behind the chat you're in.** That puts a proposal a tab away without taking you from what you're doing. A new proposal doesn't replace the one you're looking at in the tab, or one you've started answering. Each proposal opens the tab by itself only once while the app runs, so one whose tab you closed stays closed. *Not built:* opening by itself only for a proposal still waiting for an answer, and a dot on the tab for one (#1454).
- **The tab is a page about one proposal, with a band along its top that names the chat it's from and the proposal's title.** Clicking the chat's name in the band shows that chat.
- **A list of the proposal's parts runs down the left of the page, and clicking a part scrolls the page to it.** The parts are the context, then each question, its options and the agent's recommendation. The list marks the part at the top of the page. With several questions, each question's options and recommendation are indented under it.
- **Each option is a card, with its letter, its label, the line that describes it, and its body.** The card of the option the agent recommends says `Recommended`.

  **A proposal in its tab, with the band, the list of parts, the context, the comparison and the first option.**

  ![A proposal in the proposal tab](../screens/proposal-tab.png)

- **The proposal's words are drawn the way the agent's replies are, with their tables and code.** You can select them and copy them. A copy has the words without their Markdown marks, and the paragraphs of one part a line apart, where a reply's are a blank line apart.
- **The page scrolls with the keys a chat does, and `Option-Up` and `Option-Down` step it to the part before and the part after.** With Shift, they move the end of what's selected to the start of that part.
- **A picture, a video or a diagram in the proposal shows on its page, as one in a reply does.** A picture or a video is one the proposal points to in the workspace, as the file was when the agent proposed. The proposal keeps a copy, so the page shows the same on every client, however the file changes afterwards. A diagram is one the proposal draws in Mermaid.
