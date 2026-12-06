# Add project

A project is a repository on the hub, which workspaces are made in. Add project adds one, picked from the repositories your GitHub accounts can see, typed as an address, or, on this Mac, chosen as a folder.

- **Add project, at the right end of the sidebar's heading, opens the same dialog on every hub.** Its search has the keyboard as it opens. Under the search are the repositories that the hub's GitHub accounts can see. Under them is a field for the address of a repository on another host. A hub with no projects yet offers Add project in the main pane too.

  **Add project on this Mac's hub, with the repositories two GitHub accounts can see, and one picked.**

  ![Add project on this Mac's hub](../screens/add-project.png)

- **Each repository's row names it and the accounts that can see it.** The row has the repository's owner and name, says Private for a private one, and names each account as GitHub calls it.
- **On this Mac's hub, Choose a Folder… adds a checkout on this Mac.** It's at the foot of the dialog, and closes the dialog to open a folder picker. A hub on another machine has no folder to choose, so its dialog has none.

  **Add project on a hub on another Mac, with no folder to choose.**

  ![Add project on a remote hub](../screens/add-project-remote.png)

- **Typing in the search narrows the list to the repositories with what's typed in their owner or name,** whether in capitals or not. The hub is asked once typing pauses, and the list keeps what it showed until the hub answers. When nothing matches, the list says so, naming the search.
- **A long list is read a page at a time,** and the next page is read once the list is scrolled to its end. Its last row says Reading more… meanwhile.
- **Add, or Return, adds the repository picked, or the address typed.** Picking a repository empties the address, and typing an address unpicks the repository, so it's plain which will be added. The dialog closes once the hub has the project. A repository that's already a project isn't added again, and the dialog closes just the same.
- **When adding fails, the dialog says why, under the address, and stays open.** For example, no account can see the repository any more, or the address holds a password.
- **Down and Up in the search move the pick through the list a row at a time,** as clicking a row picks it. The list scrolls to keep the picked row in sight. Down with nothing picked picks the first row. The pick stops at the first and last rows, and reaching the last reads the next page, as scrolling there does. Typing still goes into the search, so a repository can be found, picked and added from the keyboard.
- **The list says why it has no repositories to show.** While it's first read, it says it's reading the repositories your GitHub accounts can see. When GitHub couldn't be read, it says so, with the hub's reason and Try Again.
- **With no GitHub account connected, the list says so, with Open Settings.** Open Settings closes the dialog and opens Git in Settings, where an account is connected. An address can still be typed and added.

  **Add project with no GitHub account connected.**

  ![Add project with no GitHub account](../screens/add-project-no-account.png)
