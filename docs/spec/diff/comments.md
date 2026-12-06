# Comments

A comment is a note on one line of a diff, for the agent to read. You can ask the agent to address the diff's comments, or add one to the chat yourself. How tall a comment and its box are among the lines is in `diff/lines.md`.

- **To comment on a line, hover it and click its add button.** The add button is a + at the end of the line's numbers, just before its code, and shows while the pointer is on the line. Side by side, each side's lines have one. The comment's box opens below the line, which stays highlighted, with its add button showing, while you write. Enter saves the comment. A comment on a line the change didn't touch, which is in both the old file and the new one, is on that line of the new file, since that's what the agent reads.

  **Writing a comment on a changed line, with one already left below it.**

  ![Writing a comment](../screens/writing-a-comment.png)

- **A saved comment shows below its line, with Edit, Delete and Add to chat under it.** The three are in a row under the comment's words, at the right. Edit opens it in its box again, and saving it keeps it in its place. Delete takes it off the diff.
- **A line with a comment always shows, rather than folding away.** A comment whose line isn't in the file any more shows at the end of the diff.
- **Add to chat puts a comment in the chat's composer, after what's typed there, so you can say more with it.** The chat then shows. The comment stays on the diff until you delete it.
- **The agent reads every saved comment with Roundhouse's tools when you ask it to, such as to address them.** It reads them oldest first. Each says its file and line, whether that line is one the change removed, and what the comment says.
- **A comment being written is kept until it's saved or cancelled, while another file shows and after the app quits.** The hub keeps it, so it shows in any other client too, and a change made there shows here. A comment that couldn't be saved comes back in its box. If someone deletes a comment while you change it, what you typed stays in the box, unsaved, as a new comment on its line.
- **You can dictate a comment as you dictate a prompt, by holding Space or `Option-Space` while it has focus.** `chats.md` says how dictating works. While it records, Finish dictation and Cancel dictation take the place of the two buttons under the box, which are Cancel and Comment, or Save while you edit a comment. Finish dictation keeps the words without saving, and Enter saves them with the last words heard. Cancel dictation puts back what was there before. Hiding the diff, showing another file, starting another comment or changing this one from another client ends the recording, and keeps the words already final. *Mac only.*
