# Proposals in the chat

The chat shows a line for each call that proposed, revised or withdrew a proposal, and a line for each answer you gave to one. Each line has the proposal's title in a chip, and Open at its end.

- **The call that made a proposal has a line that says `Proposed`, the proposal's title, how many options it has, and that it's waiting for you.** When the proposal has several questions, the line says how many questions instead. Once you've answered, the line says what you chose in place of waiting, such as `Chose A, The signal`, and whether a note went with it.

  **The line for a proposal with three options, between what the agent said before and after it.**

  ![A proposal's line in the chat](../screens/proposal-line.png)

- **Open, at the end of a proposal's line, opens the proposal in the proposal tab.** Clicking the line itself doesn't open it, since the proposal is read in its tab. `proposals/the-proposal-tab.md` says what the tab shows.
- **Your answer shows in the chat as a line like the proposal's, rather than as something you said.** It sits where the agent took your answer, and says `Answered`, the proposal's title, what you chose, and Open. Once the proposal has several revisions, it says which revision you answered, as `Chose D, The dispatcher's board, in revision 2`. The chat's outline marks it as the proposal's too, as `chats.md` says. Find doesn't look in its words, since you didn't write them.

  **Once A was chosen with a note: the proposal's line says so, and so does the line for your answer, before the agent's reply.**

  ![An answered proposal in the chat](../screens/proposal-answered.png)

- **When you ask for another round, your request shows as a line like an answer's, which says `Replied` and `Another round, with a note`.** The line of the revision you replied to says `Another round, with a note` too, where an answered one says what you chose.
- **Each revision the agent writes has a line at the call that wrote it, which says `Revised`.** Once there are several, each line says which revision its call wrote, as `Revision 2`, and what became of that revision. The newest says it's waiting for you, or what you chose. An earlier one says what you said to it, or `replaced by revision 2` when the agent revised it before you answered.

  **After you asked for another round: the first revision's line and the line for your request say so, and the call that revised the proposal has a line that's waiting for you.**

  ![A revised proposal in the chat](../screens/proposal-revised-line.png)

- **When the agent withdraws a proposal, the call that withdrew it has a line that says `Withdrew`, the proposal's title and why.** The line of the newest revision says `withdrawn` where it said it was waiting for you.
- **Until a proposal reaches the app, the call that made it is drawn as any other tool's call is.** A call whose proposal the hub refused stays drawn that way, with what went wrong. An answer whose proposal hasn't reached the app says `Answered a proposal`.
