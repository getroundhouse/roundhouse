# Proposals

An agent asks you to decide something small with a question, which takes the composer's place. Some decisions need more room than that, such as which of two architectures to build a feature on. You'd need the context, a comparison, each option in full with what it costs, and the agent's recommendation. A proposal is a page the agent writes for a decision like that, which you read and answer in a tab beside the chats. #1454 has the design.

- **An agent proposes, rather than asking a question, when an option needs more than a sentence to describe.** It proposes too when you'd need a comparison, code or a picture to judge the options. Roundhouse tells every agent this.
- **A proposal has a title, its context, and one to four questions, each with two to four options.** Each question has a short header that names it. Under each question, the agent can compare the options, such as in a table. Each option has four parts: a letter, a label, a line that describes it, and a body that says what it is and what it costs. The agent can recommend one option and say why.
- **The agent gives each option its letter, from A on, so the letters can skip one, as A, C, D.** No two options of a question have the same letter.
- **The agent carries on while you read a proposal.** Proposing doesn't wait for your answer, so the agent goes on with other work or ends its turn. Unlike a question, a proposal doesn't take the composer's place, so you can ask the agent about it before you answer.
- **Your answer reaches the agent as a prompt, which names the proposal and says what you chose.** If you wrote a note to the agent, the prompt says so, and the agent reads the note from the proposal. Once the agent has revised the proposal, the prompt says which of its revisions you answered. The proposal keeps your answer, so every client shows it.
- **The chat never shows your answer as a prompt you typed, and never makes its title from it.** In the chat, your answer is a line for the proposal, as `proposals/in-the-chat.md` says.
- **Your answer goes to the agent at once, even while it's working.** While the agent works, your answer goes to it the way a prompt you send then does, as `chats.md` says. When the agent isn't working, your answer starts a new turn.
- **While the chat's queue is held, such as after you stop the agent, your answer waits in the queue.** Taking it out of the queue takes your answer back, and the proposal waits for an answer again. In the proposal's tab, what you chose is still chosen, so you can send it again or change it. `chats.md` says how the queue shows an answer.
- **If the agent never reads your answer, such as when you stop it first, the answer's line in the chat says the agent never got it.** The proposal keeps your answer, so you can ask the agent to read it.
- *Not built:* comments on a proposal's words, its options side by side, and a guide that tells agents how to write a good proposal, as #1454's plan has them.

## Its parts

| File | Covers |
|---|---|
| `proposals/in-the-chat.md` | The lines the chat shows for a proposal, its revisions, its withdrawal and your answers |
| `proposals/the-proposal-tab.md` | The tab a proposal is read in, and the page it shows |
| `proposals/answering.md` | Choosing, writing a note, sending, and asking for another round |
| `proposals/revising-and-withdrawing.md` | What you see when the agent revises a proposal or withdraws it |
