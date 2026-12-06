# Proposals

An agent asks you to decide something small with a question, which takes the composer's place. Some decisions need more room than that, such as which of two architectures to build a feature on. You'd need the context, a comparison, each option in full with what it costs, and the agent's recommendation. A proposal is a page the agent writes for a decision like that, which you read and answer in a tab beside the chats. #1454 has the design.

- **An agent proposes, rather than asking a question, when an option needs more than a sentence to describe.** It proposes too when you'd need a comparison, code or a picture to judge the options. Roundhouse tells every agent this when it serves it tools, and the tool that proposes says so too.
- **A proposal has a title, its context, and one to four questions, each with two to four options.** Each option has a letter, starting at A, a label, a line that describes it, and a body that says what it is and what it costs. A question can compare its options, such as in a table. The agent can recommend one option and say why.
- **The agent carries on while you read a proposal.** Proposing doesn't wait for your answer, so the agent goes on with other work or ends its turn. The chat's composer stays where it is, so you can ask the agent about the proposal before you answer it.
- **Your answer reaches the agent as a prompt from the hub, which says what you chose.** It reads as `I chose A, The signal, in your proposal "Holding a train"`. If you wrote a note, the prompt says so, and the agent reads the note with its tools. If the agent has revised the proposal since, the prompt names the revision you answered.
- **The prompt with your answer is never taken for something you said.** The chat draws it as a line for the proposal, as `proposals/in-the-chat.md` says, and the chat's title is never made from it.
- **Your answer goes to the agent at once, even while it's working.** While the agent works, the answer goes into its turn, and the agent reads it at its next chance, such as when a running tool finishes. When the agent isn't working, the answer starts a new turn.
- **While the chat's queue is held, your answer waits in it, and taking it out of the queue takes the answer back.** The proposal then waits for an answer again. What you chose is still chosen in its tab, to send again or change. `chats.md` says how the queue shows an answer.
- **If the agent stops before it reads your answer, the answer's line in the chat says the agent never got it.** The proposal keeps the answer, so you can ask the agent to read it.
- *Not built:* comments on a proposal's words, its options side by side, and a guide that tells agents how to write a good proposal, as #1454's plan has them.

## Its parts

| File | Covers |
|---|---|
| `proposals/in-the-chat.md` | The lines the chat shows for a proposal, its revisions, its withdrawal and your answers |
| `proposals/the-proposal-tab.md` | The tab a proposal is read in, and the page it shows |
| `proposals/answering.md` | Choosing, writing a note, sending, and asking for another round |
| `proposals/revising-and-withdrawing.md` | What you see when the agent revises a proposal or withdraws it |
