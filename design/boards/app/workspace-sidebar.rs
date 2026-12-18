use board::prelude::*;

fn example(name: &str, what: &str, picture: Part) -> Part {
    part(name).width(332).of([picture, says(what).width(290)])
}

fn scrolling(id: &str, name: &str, picture: Part) -> Part {
    part(name).width(290).of([picture.id(id)])
}

fn unread_replies() -> Part {
    section("Unread replies").id("unread").of([
        says("Each button counts workspaces beyond that edge with an unread reply. Several unread chats in one workspace count once."),
        across().id("states").gap(Space::XLarge).align(Align::Start).of([
            scrolling("below", "At the top", scene("sidebar-top")),
            scrolling("dividers", "In the middle", scene("sidebar-middle")),
            scrolling("above", "At the bottom", scene("sidebar-bottom")),
            scrolling("update", "With an update", scene("sidebar-update")),
            scrolling("clear", "All in view", scene("unread")),
        ]),
        part("Jump to a reply").width(840).of([says(
            "Click an arrow to scroll to the nearest unread workspace in that direction. The current chat stays open. Each button disappears when no unread workspaces remain beyond its edge.",
        )]),
    ])
}

fn navigation() -> Part {
    section("Navigation").id("navigation").of([
        says("The hub and navigation stay above the list as it scrolls. Hide or show the sidebar with the top button or Cmd-B. Drag the inner edge to resize it."),
        across().gap(Space::XLarge).align(Align::Start).of([
            example(
                "Choose a hub",
                "Switch to a saved hub, pair a device or connect to another hub.",
                scene("hub-switcher-menu").cut(0, 0, 292, 251),
            ),
            example(
                "Home",
                "Home shows every workspace, including archived workspaces. Search in the sidebar is a placeholder.",
                scene("sidebar-on-home").cut(0, 0, 290, 251),
            ),
            example(
                "Create",
                "Create opens the new workspace dialog for the current project. Use the plus beside a different project to start one there.",
                scene("creating-workspace").cut(0, 122, 290, 251),
            ),
            example(
                "Sort workspaces",
                "Point at Workspaces to sort each project by your last activity or put the oldest first.",
                scene("sort-menu").cut(0, 122, 290, 251),
            ),
        ]),
    ])
}

fn projects() -> Part {
    section("Projects").id("projects").of([
        says("Add project puts a project in the list. Its workspaces stay together when you drag the project to a new position."),
        across().gap(Space::XLarge).align(Align::Start).of([
            example(
                "Expanded",
                "Click a project to fold its workspaces away. A long title ends in an ellipsis.",
                scene("titles-in-the-sidebar").cut(0, 213, 290, 372),
            ),
            example(
                "Collapsed",
                "The project counts workspaces with an unread reply or a request waiting for you.",
                scene("project-collapsed").cut(0, 213, 290, 372),
            ),
            example(
                "Moving a project",
                "Hold the project near either end of the list to scroll while dragging.",
                scene("project-dragged").cut(0, 213, 290, 372),
            ),
            example("Resizing", "Drag the highlighted edge to give workspace titles more room.", scene("sidebar-edge").cut(0, 213, 290, 372)),
        ]),
        part("Unread replies in a collapsed project").width(840).of([says(
            "The project row stands in for its workspaces. If it’s out of view, the arrow takes you to the project. Expand it to see the unread titles.",
        )]),
    ])
}

fn rows() -> Part {
    section("Workspace rows").id("rows").of([
        says("The background marks the open workspace. A bright title means there’s an unread reply or an agent is waiting for you. Only unread replies count toward the arrows."),
        across().gap(Space::XLarge).align(Align::Start).of([
            example(
                "Selected and unread",
                "Green and red numbers give lines added and removed. Older counts are fainter.",
                scene("unread").cut(0, 248, 290, 218),
            ),
            example(
                "Under the pointer",
                "The pencil marks a draft, the clock a cache about to expire. Point at a row to show Archive.",
                scene("row-end").cut(0, 248, 290, 218),
            ),
            example(
                "Right-click",
                "Mark a workspace read or unread, edit its title, ask for a new title, copy its link or archive it.",
                scene("workspace-menu").cut(0, 248, 314, 254),
            ),
            example(
                "Archiving",
                "The row stays until the worktree is out of the way. Restore an archived workspace from Home.",
                scene("archiving").cut(0, 248, 290, 218),
            ),
        ]),
    ])
}

fn footer() -> Part {
    section("Build and settings").id("footer").of([
        says("The gear opens Settings. The build number gives way to progress or a problem while checking for updates."),
        across().gap(Space::XLarge).align(Align::Start).of([
            example("Help", "Check for updates or open the changelog.", scene("help-menu").cut(0, 684, 290, 176)),
            example("Checking", "The controls stay in place while the app checks.", scene("checking-for-updates").cut(0, 684, 290, 176)),
            example(
                "Update ready",
                "Keep the card two grey steps above the sidebar, even when the update is finishing and the main button is gone.",
                scene("update-ready").cut(0, 684, 290, 176),
            ),
            example("Update problem", "Point at the message for details.", scene("update-problem-card").cut(0, 684, 322, 176)),
        ]),
    ])
}

fn download() -> Part {
    section("Downloading an app update").id("download").of([
        says("Automatic checks stay quiet. Once a download starts, the fan’s lights take the build number’s place. The whole percentage shows progress between dots."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Starting").of([scene("update-download-start").cut(0, 815, 290, 45)]),
            part("Downloading").of([scene("downloading-update").cut(0, 815, 290, 45)]),
            part("Size unknown").of([scene("update-download-unknown").cut(0, 815, 290, 45)]),
            part("Verifying").of([scene("verifying-update").cut(0, 815, 290, 45)]),
        ]),
        says("Each dot catches the light, then settles to copper. Ease to the share received over PANEL with ease-out cubic. Stop when the download pauses. Under Reduce Motion, jump to each value."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Narrowest").of([scene("update-download-narrow").cut(0, 815, 220, 45)]),
            part("Widest").of([scene("update-download-wide").cut(0, 815, 480, 45)]),
        ]),
        says("Center the label and dots together beside the buttons, with equal room above the letters and below the dots. Leave one dot’s spacing after the track and percentage to keep them clear of Help."),
        says("A wider sidebar fits more dots. A narrow one shortens the label so 100% fits."),
        says("Show Update ready only once the file passes verification. Never make a fast download wait for the motion."),
    ])
}

pub fn workspace_sidebar() -> Board {
    board("Workspace sidebar").status(Status::Ready).of([
        says("Find a workspace, see which agents need you and reach unread replies beyond the visible list."),
        section("In the window").id("placement").of([
            says("Only the project list scrolls. Two unread workspaces are above this view and one is below."),
            scene("sidebar-middle").window().cut(0, 0, 1320, 860).id("window"),
        ]),
        section("Room for the chat").id("narrow").of([
            says("Keep 360 points for the workspace. When both sidebars no longer fit, put Changes away first. Then put the workspace list away. Keep the widths and open sidebars the person chose."),
            across().gap(Space::XLarge).align(Align::Start).of([
                part("With the workspace list").of([scene("workspace-one-sidebar")]),
                part("At the minimum width").of([scene("workspace-smallest")]),
                part("Open Changes over the chat").of([scene("workspace-smallest-changes")]),
            ]),
            says("When the header runs out of room, keep the workspace title and move the repository, branch and base to the card on the title."),
            says("The usual buttons and shortcuts show a sidebar over the workspace when it cannot fit alongside. Choose a workspace or file, or click outside, to put it away again."),
        ]),
        projects(),
        rows(),
        section("The workspace mark").id("mark").of([
            says("The fan shows activity. Its colour follows the pull request. A red centre means the agent stopped short."),
            stack().id("marks").gap(Space::Large).of([
                each([Work::NoPr, Work::Draft, Work::Open, Work::Queued, Work::Merged, Work::Closed])
                    .down([Signal::Idle, Signal::Working, Signal::SettingUp, Signal::Background, Signal::Failed])
                    .draws(mark_sizes),
                frame("tasks", values::task_marks()),
            ]),
        ]),
        navigation(),
        unread_replies(),
        footer(),
        download(),
    ])
}
