use board::prelude::*;
use client_ui::sidebar::{PlusView, SectionView, Shortcut, SidebarView};

fn sidebar(id: &str, view: SidebarView) -> Part {
    sidebar_at(id, view, 289)
}

fn sidebar_at(id: &str, view: SidebarView, width: u16) -> Part {
    stack().width(width).of([frame(id, client_ui::sidebar::workspace_sidebar(view))])
}

fn with_navigation(id: &str, view: SidebarView) -> Part {
    stack()
        .width(289)
        .of([holder(id, client_ui::sidebar::workspace_sidebar(view)).of([scene("sidebar-top").cut(0, 0, 289, 213)])])
}

fn layout(id: &str, title: &str, view: SidebarView) -> Part {
    part(title).width(289).of([sidebar(id, view)])
}

fn full_layout(id: &str, title: &str, view: SidebarView) -> Part {
    part(title).width(289).of([with_navigation(id, view)])
}

fn layouts() -> Part {
    section("One list, four layouts").id("layouts").of([
        says("See the same five workspaces by project, by status, in sections you name or by your last activity."),
        across().id("arrangements").align(Align::Start).gap(Space::XLarge).of([
            full_layout("by-project", "By project", SidebarView::Projects),
            full_layout("by-status", "By status", SidebarView::Status),
            full_layout("my-sections", "My sections", SidebarView::Sections(SectionView::Open)),
            full_layout("recent", "Activity date", SidebarView::Recent),
        ]),
        stack().width(1050).gap(Space::Large).of([
            explained(
                "By status",
                "Show questions and approvals under Needs you first. Put workspace creation, setup and running agents under Working, then everything else under Idle. An unread reply brightens the title in any group. The fan’s colour shows the pull request’s state.",
            ),
            explained(
                "One section for the job",
                "You or an agent can group workspaces from different projects. New routes brings the routes in atlas and the map in guide together. Each workspace keeps its project.",
            ),
            explained(
                "Optional section icons",
                "You or an agent can choose an icon beside a section’s name. The name stays visible with or without an icon. Leave Unsorted plain.",
            ),
            explained(
                "Finding the project",
                "Keep rows one line tall. In sections, status groups, dates and pins, show the project on hover or keyboard focus. Skip the tooltip when the heading or filter already names the project.",
            ),
            explained(
                "What the plus fills in",
                "Beside a project it chooses that project. Beside a section it chooses that section and you pick the project in the dialog. A date or status can’t fill in either.",
            ),
            explained(
                "What stays put",
                "Keep project order and folds for By project. The other layouts show work even from folded projects. Drag a section by its heading, just like a project. Its rows move with it. The other sections slide aside as it crosses their middle. Pinned and Unsorted stay put. Status and date headings stay open in a fixed order.",
            ),
            explained(
                "Where new work lands",
                "Workspaces without a section land in Unsorted. Drag a row back there to take it out. Rename or remove a section from its menu. Removing it returns its rows to Unsorted.",
            ),
        ]),
    ])
}

fn toolbar_details() -> Part {
    section("The controls in use").id("toolbar-details").of([
        says("Keep the sliders, funnel and plus under Search as the workspaces scroll. The plus opens Add project and Add section in every layout. Create still starts a workspace."),
        across().id("toolbar-menus").align(Align::Start).gap(Space::XLarge).of([
            part("Group and sort").of([sidebar_at("grouping", SidebarView::Arrange, 289)]),
            part("Filter by project").of([sidebar_at("pick-project", SidebarView::Filter(""), 289)]),
            part("Add a project or section").of([sidebar_at("add-menu", SidebarView::Adding, 289)]),
        ]),
        says("Show “Add project or section” on hover or focus. After saving a section, switch to My sections and reveal it. Cancel leaves the layout alone."),
        across().id("workspace-reveal").align(Align::Start).gap(Space::XLarge).of([
            part("At rest").of([sidebar_at("quiet", SidebarView::Shortcuts(Shortcut::Rest), 289)]),
            part("Over the heading").of([sidebar_at("over-heading", SidebarView::Shortcuts(Shortcut::Heading), 289)]),
            part("Over or focused on the plus").of([sidebar_at("over-plus", SidebarView::Shortcuts(Shortcut::Button), 289)]),
        ]),
        says("Hover over a project or named section heading, or focus it with the keyboard, to reveal its workspace plus. Keep the button’s right edge fixed. Keep it visible while moving from the heading to the button. On a device without hover, leave the shortcut visible."),
    ])
}

fn project_picker() -> Part {
    section("Find a project").id("project-picker").of([
        says("The funnel opens a search field with the cursor ready. Type to narrow the list of projects. Keep the workspace list as it is until you choose one."),
        across().id("project-results").align(Align::Start).gap(Space::XLarge).of([
            part("Type a name").of([sidebar_at("result", SidebarView::Filter("atl"), 289)]),
            part("No matches").of([sidebar_at("no-result", SidebarView::Filter("west"), 289)]),
            part("Choose atlas at 220 points").of([sidebar_at("applied", SidebarView::FilteredSections, 220)]),
        ]),
        stack().width(1050).gap(Space::Medium).of([
            explained(
                "Choose a project",
                "Keep the search field in place while the results scroll. Use the arrow keys and Enter or click a project. Escape dismisses the picker without changing the filter.",
            ),
            explained(
                "Clear the search or the filter",
                "The × in the field clears the search. The × beside the chosen project returns to All projects. Open the funnel again to switch projects.",
            ),
        ]),
    ])
}

fn controls() -> Part {
    section("Across layouts").id("controls").of([
        says("Pick a layout and a project independently. Keep pinned workspaces above the groups in any layout."),
        across().id("modifiers").align(Align::Start).gap(Space::XLarge).of([
            layout("arrange", "Fixed order by date", SidebarView::ArrangeRecent),
            layout("only-atlas", "One project by status", SidebarView::Filtered),
            layout("pin", "Pinned above projects", SidebarView::Pinned),
        ]),
        stack().width(1050).gap(Space::Large).of([
            explained(
                "Arrange workspaces",
                "Keep the sliders icon visible. Show “Arrange workspaces” on hover. Check the current layout and sort order in the menu.",
            ),
            explained(
                "Sort within groups",
                "The two sort choices order rows inside each group. Activity date always uses Last active, newest first, so hide the sort choices there.",
            ),
            explained(
                "One project",
                "Choose atlas to filter every group, including Pinned. Show the project name beside the funnel so you can see the filter. Clear it to see all projects again. In By project, omit the repeated folder heading.",
            ),
            explained(
                "One place per pin",
                "Drag “Add a station map” onto Pinned or use its row menu. It keeps its project and section. Pins scroll with the list and follow the current sort order.",
            ),
            explained(
                "Unread replies",
                "Count each matching workspace once, including pins. Skip filtered projects. Jump to the nearest unread row beyond that edge, or its folded heading. Keep the chat open.",
            ),
        ]),
    ])
}

fn plus_motion() -> Part {
    section("The workspace plus").id("plus-motion").of([
        says("Keep Create under Home in every layout. Point at the plus beside a project or section, or focus it with the keyboard, to reveal New workspace. At minimum width, shorten it to Workspace."),
        across().id("hover-examples").align(Align::Start).gap(Space::XLarge).of([
            layout("still-plus", "At rest", SidebarView::Plus(PlusView::AtRest)),
            layout("project-plus", "In a project", SidebarView::Plus(PlusView::OverWorkspace)),
            layout("section-plus", "In a section", SidebarView::Plus(PlusView::OverSection)),
            part("At 220 points").width(220).of([sidebar_at("narrow-plus", SidebarView::Plus(PlusView::NarrowSection), 220)]),
        ]),
        says("Grow left from the plus and fade the words in over FADE with ease-out cubic. Keep the right edge fixed through the press. Reverse when the pointer leaves the whole button or focus moves away. With Reduce Motion, switch immediately."),
    ])
}

fn moving_between_sections() -> Part {
    section("Moving a workspace").id("moving").of([
        says("A workspace belongs to at most one named section. Drag “Add a station map” from New routes to Fare changes. It stays in guide and its unread reply moves with it."),
        says("Drop on a heading or a row under it. Highlight only valid destinations. Drag a pin to any section or Unsorted to unpin it there. In the other layouts, drag it back to its project, status or day."),
        across().id("pin-drag").align(Align::Start).gap(Space::XLarge).of([
            example("First pin", "Use the toolbar’s space to keep the list still.", scene("sidebar-first-pin").cut(0, 175, 290, 435)),
            example(
                "Unpin into a section",
                "Drop alder on Release notes to move it there.",
                scene("sidebar-unpin-into-section").cut(0, 175, 290, 435),
            ),
        ]),
        says("While dragging a pin, show its return group even when empty, including Other workspaces when filtered to one project. Hide temporary headings when the drag ends."),
        across().id("section-move").align(Align::Start).gap(Space::XLarge).of([
            layout("before-move", "Before the drag", SidebarView::Sections(SectionView::Open)),
            layout("one-section", "After the drop", SidebarView::Sections(SectionView::Moved)),
            part("Check the project").width(289).of([
                frame("project-tip", client_ui::sidebar::ProjectTip),
                says("Hover over the title or focus the row with the keyboard to see the project. Screen readers announce it with the title."),
            ]),
        ]),
    ])
}

fn section_states() -> Part {
    section("Open, folded and empty sections").id("folding").of([
        says("Click a section name to fold or expand it. Other sections and layouts stay as you left them."),
        across().id("section-fold").align(Align::Start).gap(Space::XLarge).of([
            layout("open-section", "Fare changes open", SidebarView::Sections(SectionView::Open)),
            layout("folded-section", "Fare changes folded", SidebarView::Sections(SectionView::Collapsed)),
            layout("empty-section", "After archiving both", SidebarView::Sections(SectionView::EmptySection)),
        ]),
        stack().width(1050).gap(Space::Large).of([
            explained(
                "One workspace needs you",
                "An agent in Update fares is waiting for an answer. The folded heading counts each workspace with a waiting request or an unread reply once. Unread arrows count only workspaces with unread replies and take you to the folded heading.",
            ),
            explained(
                "Keeping an empty section",
                "After you archive the last workspace, the section keeps its name and position. Hover over the heading or focus it to reveal the plus. Use it to start work there again, or remove the section from its menu. This applies to sections you or an agent created.",
            ),
        ]),
    ])
}

fn minimum() -> Part {
    section("At minimum width").id("minimum").of([
        says("Keep the sliders, funnel and Add menu visible at 220 points. New routes has an icon and Fare changes has none. Shorten long titles and project filters with an ellipsis. Leave room for both the × and the plus."),
        across().id("small-layouts").gap(Space::XLarge).align(Align::Start).of([
            sidebar_at("small-project", SidebarView::Projects, 220),
            sidebar_at("small-section", SidebarView::Sections(SectionView::OneIcon), 220),
            sidebar_at("small-filter", SidebarView::Filtered, 220),
            sidebar_at("long-filter", SidebarView::LongFilter, 220),
        ]),
    ])
}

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
                "Home shows every workspace, including archived workspaces. Search finds prompts and replies across the hub.",
                scene("sidebar-on-home").cut(0, 0, 290, 251),
            ),
            example(
                "Create",
                "Create starts with the filtered project, or the current project when there’s no filter. A project’s plus selects that project.",
                scene("creating-workspace").cut(0, 122, 290, 251),
            ),
            example(
                "Arrange workspaces",
                "Use the sliders to group and sort workspaces. The funnel filters the list to one project.",
                sidebar("navigation-arrange", SidebarView::Arrange),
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
        part("Empty project").width(289).of([
            with_navigation("first-empty", SidebarView::EmptyProject),
            says("Give each empty project one short row. Click the project to hide it or bring it back. The plus works either way."),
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
                "Pin or unpin a workspace, mark it read or unread, edit its title, ask for a new title, copy its link or archive it.",
                scene("workspace-menu").cut(0, 248, 314, 287),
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
        toolbar_details(),
        project_picker(),
        layouts(),
        controls(),
        plus_motion(),
        moving_between_sections(),
        section_states(),
        minimum(),
        section("In the window").id("placement").of([
            says("Only the workspace list scrolls. Two unread workspaces are above this view and one is below."),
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
