# Comments

A comment is a note on one line of a diff, for the agent to read. You can ask the agent to address the diff's comments, or add one to the chat yourself.

- **To comment on a line, hover it and click its add button.** The comment's box opens below the line, which stays marked while you write. Enter saves the comment. A comment on a line both sides have goes on the file as it is now, since that's what the agent reads.

  **Writing a comment on a changed line, with one already left below it.**

  ![Writing a comment](../screens/writing-a-comment.png)

- **A saved comment shows below its line, with Edit, Delete and Add to chat beside it.** Edit opens it in its box again, and saving it keeps it in its place. Delete takes it off the diff.
- **A line with a comment always shows, rather than folding away.** A comment whose line isn't in the file any more shows at the end of the diff.
- **Add to chat puts a comment in the chat's composer, after what's typed there, so you can say more with it.** The chat then shows. The comment stays on the diff until you delete it.
- **The agent reads every saved comment with Roundhouse's tools when you ask it to, such as to address them.** It reads them oldest first. Each says its file and line, whether that line is one the change removed, and what the comment says.
- **A comment being written is kept until it's saved or cancelled, while another file shows and after the app quits.** The hub keeps it, so it shows in any other client too, and a change made there shows here. A comment that couldn't be saved comes back in its box. If someone deletes a comment while you change it, what you typed stays as a new comment on its line.
- **You can dictate a comment as you dictate a prompt, by holding Space or `Option-Space` while it has focus.** While it records, dictation's buttons take the place of the box's. Finish dictation keeps the words without saving, and Enter saves them with the last words heard. Cancel dictation puts back what was there before. Hiding the diff or showing another file ends the recording, and keeps the words already final.
