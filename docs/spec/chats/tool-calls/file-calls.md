# File calls

A file the agent read, wrote or edited.

- **On its line:** the file's name, and how many lines the agent read or wrote, such as `Read 10 lines`. An edit shows how many lines it added and removed, such as `+5 −2`. A change to several files at once says how many, such as `Edit 2 files`.
- **Opened:** for a read, the lines the agent read, numbered as they are in the file. For an edit, its diff, with the file's line numbers and the changed words picked out, as in the diff tab. The file's full path is above them.

  **Each kind of file call: a read, an edit opened to its diff, a new file, an edit that failed, and a write over a file that was there.** *Unconfirmed.*

  ![File calls, an edit opened to its diff](../../screens/tool-files.png)

- **Only file calls:** hovering an edit shows its diff without opening it, so you can check a change at a glance.

  **An edit's diff, shown while it's hovered.** *Unconfirmed.*

  ![An edit's diff in a preview](../../screens/tool-edit-preview.png)
