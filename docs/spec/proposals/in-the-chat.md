# Proposals in the chat

The chat shows a line where each call that proposed, revised or withdrew a proposal is, and a line for each answer you gave to one. Each line starts with a word for what happened, then has the proposal's title, and an Open button at its end.

- **The call that made a proposal has a line that says `Proposed`, the proposal's title, how many options it has, and that it's waiting for you.** When the proposal has several questions, the line says how many questions instead. Once you've answered, the line says what you chose in place of waiting, such as `Chose A, The signal`, and whether a note went with it.

  **The line for a proposal with three options, between what the agent said before and after it.**

  ![A proposal's line in the chat](../screens/proposal-line.png)

- **The Open button at the end of a proposal's line opens the proposal in the proposal tab.** Clicking anywhere else on the line doesn't open it. `proposals/the-proposal-tab.md` says what the tab shows.
- **Your answer shows in the chat as a line like the proposal's, rather than as a prompt you typed.** It sits at the point in the chat where the agent received your answer. It says `Answered`, the proposal's title and what you chose, and has an Open button. Once the agent has revised the proposal, the line says which of its revisions you answered, as `Chose D, The dispatcher's board, in revision 2`. The outline at the chat's right has a mark for it, as `chats.md` says. Find doesn't look in it, since it shows what you chose rather than words you wrote.

  **Once A was chosen with a note: the proposal's line says so, and so does the line for your answer, before the agent's reply.**

  ![An answered proposal in the chat](../screens/proposal-answered.png)

- **When you ask for another round, your request shows as a line like an answer's, which says `Replied` and `Another round, with a note`.** The line of the proposal's revision you replied to says `Another round, with a note` too, where an answered one says what you chose.
- **Each revision of a proposal has a line where the call that wrote it is in the chat, which says `Revised`.** Once the agent has revised a proposal, each of its lines says which revision its call wrote, as `Revision 2`, and what became of that revision. The newest says it's waiting for you, or what you chose. An earlier one says what you chose, or `Another round, with a note`, or `replaced by revision 2` when the agent revised it before you answered.

  **After you asked for another round: the first revision's line and the line for your request say so, and the call that revised the proposal has a line that's waiting for you.**

  ![A revised proposal in the chat](../screens/proposal-revised-line.png)

- **When the agent withdraws a proposal, the call that withdrew it has a line that says `Withdrew`, the proposal's title and why.** The line of the proposal's newest revision says `withdrawn` where it said it was waiting for you.
