# A file's diff

Clicking a file in Changes shows its diff in the file tab, the workspace's one tab for a file. The diff shows what the workspace changed in the file, with the lines around each change, so you can review it where you talk to the agent.

- **Clicking a file in Changes shows its diff in the file tab, which is the leftmost of the workspace's tabs.** So it's in the same place however many chats are open. A workspace has one file tab, so clicking another file shows that file in it, and reviewing a branch doesn't leave a tab for every file.

  **The file tab, leftmost, before the chat's tab, with its name in italics.**

  ![The file tab beside a chat's tab](../screens/file-tab.png)

- **The file tab covers the chat and its composer until you click a chat's tab, and stays open behind the chats until you close it.** `Cmd-W` closes the file tab while it shows, rather than the chat behind it, and `Ctrl-Tab` comes to it after the last chat. A reply that comes in the chat it covers stays unread until that chat shows.
- **A bar along the top of the file tab names the file, with its folders before its name, and says what a renamed file was called.** A button after the path copies it. The button shows only while the pointer is on the bar.
- **A file's changes show with three lines either side, and the lines between fold into a row that says how many there are.** Arrows on the row show 20 more lines at a time, or all of them when there are no more than 20. So you can read the code around a change without leaving the diff.

  **A file's diff in the file tab, with a comment on a changed line, and the lines far from the change folded.**

  ![A file's diff with a comment](../screens/diff.png)

- **Every fold opens, however big the file is.** A file too big to be read whole is read a page at a time, as its folds open. When the file as it was can't be read at all, its folds have no arrows.
- **What you've opened of a file stays open when its diff is read again, such as at the end of a turn, and while another file shows.** Your place in the diff stays where it was too. Closing the file tab folds every file again, so a file opened afresh shows only its changes.
- **A file whose name isn't valid UTF-8 says its changes can't be shown, in place of its diff.** Linux allows such a name, but the app is sent it with those bytes replaced, so it names no file. Its row in Changes still shows its lines added and removed.
- **Nothing more is read of a workspace's changes while it's being archived.** A file whose diff was read before still shows it, and any other says its changes couldn't be read.
