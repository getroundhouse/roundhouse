# Order

The order of the workspaces within each project in the sidebar, the order of the projects, and dragging a project to move it.

## The workspaces

- **Each project's workspaces are listed with the one last active first,** unless you choose oldest first instead.
- **The order is chosen from a button at the heading over the projects,** just before Add project. The button shows only while the pointer is on the heading, or the keyboard's focus is on the button, which keeps the list quiet. Its menu ticks the order chosen, which lasts once the app quits. The projects keep their order whichever is chosen.

  **The menu of orders, opened from the button at the heading, with the one chosen ticked.**

  ![The menu that chooses the order](../screens/sort-menu.png)

- **Last active puts first the workspace someone most recently did something in,** by the hub's clock, so every client shows the same order. What counts is making the workspace, making a chat in it, sending one of its agents a prompt, and answering one of its agents' questions or approvals. Nothing the agents do counts, not even finishing a turn, so the workspaces at work stay where they are until someone turns to one.
- **A prompt counts as it's sent, or as it's queued for when the agent finishes,** rather than when the queue sends it, so a workspace doesn't jump up long after anyone touched it.
- **Listed last active first, a new workspace starts at the top of its project,** since making it counts as doing something in it. The note in the sidebar that a workspace is on its way shows where it will go.
- **While someone is using the list, the order holds still,** so a row doesn't move out from under a click. The order holds while the pointer moves over the list, for a moment after it stops, and while a row's menu is open. Pressing a key ends the hold until the pointer moves again, so the order goes on changing while someone types with the pointer resting on the list. Choosing another order from the heading takes at once.
- **When the order changes, or a row comes or goes, each row that moves slides to its new place,** so it's plain where it went.

## The projects

- **Dragging a project's row moves the project, with its workspaces, among the others.** Its row and its workspaces follow the pointer up and down the list together, over the other projects, which slide out of the way as it passes them. Held near the top or the bottom of the list, it scrolls the list, so a project can be taken past what's in sight. The pointer is an open hand over a project's row, as `look.md` says of what can be dragged. A press that doesn't move still collapses the project.

  **The first project held partway down over the second, on its raised surface. It covers less than half of the second, so its place is still empty.**

  ![A project being dragged](../screens/project-dragged.png)

- **The projects' order lasts once the app quits,** on this computer. Until a project is dragged, the projects are in the order the hub lists them, and one added later goes after those that have been placed.
- **`Cmd-Option-Up` and `Cmd-Option-Down` go in the order shown,** of the projects and of the workspaces in each.
