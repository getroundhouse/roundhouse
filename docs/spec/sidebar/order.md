# Order

The order of the workspaces within each project in the sidebar, the order of the projects, and dragging a project to move it. `Cmd-Option-Up` and `Cmd-Option-Down` go to the workspace above or below in the order shown, as `sidebar/back-and-forward.md` says.

## The workspaces

- **Each project's workspaces are listed with the one last active first,** which is the one someone most recently did something in, unless you choose to list them oldest first, by when each was made.
- **The order is chosen from a button at the heading over the projects,** just before Add project, which `sidebar.md` has. The button shows only while the pointer is on the heading, or the keyboard's focus is on the button, so the list isn't cluttered with it. The order chosen lasts once the app quits, on this Mac, and the button's menu ticks it. The projects keep their order whichever is chosen.

  **The menu of orders, opened from the button at the heading, with the one chosen ticked.**

  ![The menu that chooses the order](../screens/sort-menu.png)

- **Last active puts first the workspace someone most recently did something in,** and every device shows the same order. What counts is making the workspace, making a chat in it, sending one of its agents a prompt, answering a question from one of its agents, and approving or refusing what one asked to do. Nothing the agents do counts, not even finishing a turn, so workspaces whose agents are busy keep their place until you do something in one.
- **A prompt counts when it's sent, and one queued while the agent is still working counts when it's queued,** not later when it goes to the agent, so a workspace doesn't jump up long after anyone touched it.
- **In the last-active order, a new workspace starts at the top of its project,** since making it counts as doing something in it. The row that says `Creating a workspace…` is already where it will go. If the workspace can't be made, that row goes, and the rows under it close up.
- **While someone is using the list, the order holds still,** so a row doesn't move out from under a click. It holds while the pointer is over the list, for a moment after it stops moving, and while a row's menu is open. Pressing a key ends the hold until the pointer moves again, so the order goes on changing while someone types with the pointer resting on the list. Choosing another order from the heading takes effect at once.
- **When the order changes, or a row comes or goes, each row that moves slides to its new place,** so it's plain where it went.

## The projects

- **Dragging a project's row moves the project, with its workspaces, among the others.** Its row and its workspaces follow the pointer up and down the list together, over the other projects, which slide out of the way as it passes them. Holding it near the top or bottom of the list scrolls the list, the faster the closer it is to the edge or the further past it, so a project can be taken past what's in sight. The pointer is an open hand over a project's row, as `look.md` says of what can be dragged. A press that doesn't move still collapses the project.

  **The first project held partway down over the second, on its raised surface. It covers less than half of the second, so its place is still empty.**

  ![A project being dragged](../screens/project-dragged.png)

- **The projects' order lasts once the app quits,** on this Mac. Until a project is dragged, the projects are listed by name. One added later goes after the projects already placed by dragging.
