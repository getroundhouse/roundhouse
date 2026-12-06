# The file tab and a file's diff

A workspace has a single tab for showing a file, the file tab. Clicking a file in Changes, the sidebar's list of the files the workspace changes, shows its diff there, and a file opened from All files shows there too, as `files.md` says.

- **Clicking a file in Changes shows its diff in the file tab, which is the leftmost of the workspace's tabs.** So it's in the same place however many chats are open. A workspace has one file tab, so clicking another file shows that file in it, and reviewing a branch doesn't leave a tab for every file.

  **The file tab, leftmost, before the chat's tab, with its name in italics.**

  ![The file tab beside a chat's tab](../screens/file-tab.png)

- **The file tab covers the chat and its composer until you click a chat's tab, and stays open behind the chats until you close it.** `Cmd-W` closes the file tab while it shows, rather than the chat behind it. `Ctrl-Tab`, which steps through the tabs, reaches it after the last chat. A reply that comes in the chat it covers stays unread until that chat shows.
- **The file bar along the top of the file tab names the file, with its folders before its name, and says what a renamed file was called.** After the name, a renamed file's bar says `from` and its old path. A button after the path copies it. The button shows only while the pointer is on the file bar.
- **A file's changes show with three lines either side, and the lines between fold into a row that says how many there are.** Each change shows with the three unchanged lines before it and the three after it. The unchanged lines between two changes fold, and so do those before the first change and after the last. Arrows on the row open 20 more of its lines at a time, next to the change above or the change below, or all of them when there are no more than 20 between two changes. A fold that takes in the whole file, where no line changed, opens all at once too. Each arrow says what it shows while the pointer is on it. How the row is drawn is in `diff/lines.md`.

  **A file's diff in the file tab, with a comment on a changed line, and the lines far from the change folded.**

  ![A file's diff with a comment](../screens/diff.png)

- **A file's folds open however big the file is, unless the file as it was at the base can't be read.** Then its folds have no arrows. In a file too big for the app to fetch whole, a fold's lines show a moment after it opens, and a line over 16 KB shows only its start, ending in an ellipsis. Shown as the whole file, as `diff/views.md` says, such a file shows only the lines read so far, with the rest folded.
- **What you've opened of a file stays open when its diff updates, such as at the end of a turn, and while another file shows.** When the diff updates, the line at the top of the view stays where it is too. A file shown again after another starts at its top, with what you opened still open. What you opened is forgotten once the workspace's changes are compared against another commit, since the same line numbers may then be other lines. Closing the file tab folds every file again, so a file opened afresh shows only its changes.
- **A file whose name isn't valid UTF-8 says its changes can't be shown, in place of its diff.** Such a name has bytes that aren't text, so the app can't name the file to show it. Its row in Changes still shows its lines added and removed.

  | Where the worktree is | A name that isn't valid UTF-8 |
  |---|---|
  | Mac | Can't happen, since a Mac's disks take only names that are valid UTF-8 |
  | Linux | Can happen, and shows as this rule says |
  | Windows | Not known to happen, since git gives a Windows name as UTF-8 |

- **While a workspace is being archived, a file whose diff you've already opened still shows it, and any other file says its changes couldn't be read.** The workspace is going, so nothing more about its changes comes in.
