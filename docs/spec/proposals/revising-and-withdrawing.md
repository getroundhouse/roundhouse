# Revising and withdrawing

The agent can change a proposal after it made it. It writes a new revision of the proposal, or it withdraws the proposal once it won't use it. That way a decision stays one proposal, whose revisions you read in order.

- **The agent revises a proposal rather than proposing it again, whether or not you've answered it.** It revises one when you ask for another round, when it learns something that changes the options, or when you want to decide again. It writes the whole proposal again, and says what changed since the proposal's revision before. Roundhouse tells every agent to change a proposal this way.
- **The tab shows the proposal's newest revision, which starts with what changed since the one before.** What changed comes first in the list of parts too, before the context.

  **The second revision, which dropped B and added D: what changed first, and the options A, C and D.**

  ![A revised proposal in the proposal tab](../screens/proposal-revised.png)

- **A revision of the proposal that the agent writes while you're answering waits until you show it.** You're answering while the tab is in front in the workspace you're looking at, or while it holds something you've chosen or written and not sent. The tab stays on the revision you were answering, and a banner says the agent wrote a newer one. Another round and Send are off, since you'd be answering a revision the agent has replaced.

  **The agent revised while you were answering: the banner, the first revision still on the page, and Another round and Send off.**

  ![A proposal the agent has revised since, in the proposal tab](../screens/proposal-held.png)

- **The banner's button, such as `Show revision 2`, shows the newer revision from its top, and so does the Open button on a line of the proposal in the chat.** Your note goes on to the newer revision. So does each choice whose option is still there, under the same letter in the same question.
- **When you aren't answering, a newer revision of the proposal takes the older one's place in the tab at once.**
- **The agent withdraws a proposal it won't use, and says why.** It withdraws one when the proposal is obsolete, such as when you decided another way in the chat. Roundhouse tells every agent to withdraw each proposal it won't use, rather than leave it waiting for you. A proposal whose newest revision you've answered by choosing can't be withdrawn. A withdrawn proposal can't be revised, so the agent proposes again instead.
- **A withdrawn proposal's tab says why in a banner across the top of its page, and you can't answer it or ask for another round.** The tab has no bar at its foot, and the cards have no Choose buttons. An answer you'd started and not sent can't be sent, and doesn't stop a new proposal from opening in the tab.

  **A withdrawn proposal in its tab.**

  ![A withdrawn proposal in the proposal tab](../screens/proposal-withdrawn.png)

- *Not built:* a timeline of a proposal's revisions, in the sidebar of changes, where choosing one shows it (#1454).
