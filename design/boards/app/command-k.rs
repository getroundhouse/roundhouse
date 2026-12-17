use board::prelude::*;

fn quick() -> Part {
    section("Switch workspaces and run commands").id("quick").of([
        says("Press Cmd-K and Enter to return to the workspace you just left. Type a name, a title, a branch or a pull request number to find a workspace on this hub."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Cmd-K").width(872).of([screen("command-palette").cut(224, 70, 872, 508)]),
            part("Workspaces and commands").width(872).of([
                screen("palette-workspaces").cut(224, 70, 872, 560),
                says("Active workspaces come first. Within each set, exact names, branches and PR numbers come before partial matches. Recency breaks ties."),
            ]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("In a narrow window").width(640).of([
                screen("palette-narrow").cut(0, 70, 640, 662),
                says("Below 700 points, the filters move below the query. Each workspace gets two lines. In wider windows the palette grows to 840 points, shortening the branch first."),
            ]),
            part("An exact command").width(872).of([
                screen("palette-exact").cut(224, 70, 872, 348),
                says("Type new workspace and press Enter to open the creation dialog. An exact command comes before a partial workspace match."),
            ]),
            part("Commands only").width(872).of([
                screen("palette-commands").cut(224, 70, 872, 328),
                says("Start with > to see the commands available here, including Settings."),
            ]),
        ]),
    ])
}

fn search() -> Part {
    section("From the palette to transcripts").id("entry").of([
        says("Choose Search transcripts or press Cmd-Enter to keep the words and both filters. Escape brings back the selection in the palette. Cmd-Shift-K and Search in the sidebar open transcript search directly."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Search the hub").width(1056).of([
                screen("transcript-start").cut(132, 70, 1056, 580),
                says("Transcript search expands to 1024 points to show the list of workspaces and the exchange side by side."),
            ]),
            part("Read the exchange").width(1056).of([
                screen("transcript-groups").cut(132, 70, 1056, 610),
                says("Click a workspace or use Up and Down to preview a match. Each message counts once. The age under the count is how long ago the newest match was sent. Double-click the row or press Enter to open the highlighted message."),
            ]),
            part("An older match in a narrow window").width(640).of([
                screen("transcript-older").cut(0, 70, 640, 518),
                says("Cmd-G and Cmd-Shift-G move between matches in the workspace. The preview shows the highlighted message’s age and local time beside the author. The list keeps the age of the newest match."),
            ]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("No quick match").width(872).of([
                screen("palette-no-workspace").cut(224, 70, 872, 240),
                says("Search transcripts stays below the scrolling results. When nothing else matches, Enter takes you there."),
            ]),
            part("A phrase in a prompt").width(1056).of([screen("transcript-search").cut(132, 70, 1056, 610)]),
        ]),
    ])
}

fn narrow() -> Part {
    section("Search in small windows").id("narrow").of([
        says("Below 700 points, the list and the exchange take turns using the full width. That leaves room for each title and for reading a conversation."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Workspaces and commands").width(480).of([
                screen("palette-compact").cut(0, 70, 480, 740),
                says("The project, workspace name, pull request and age go below the title. A matching branch appears there too."),
            ]),
            part("Matching workspaces").width(480).of([
                screen("transcript-results").cut(0, 70, 480, 518),
                says("Click a workspace or press Cmd-Enter to preview the exchange. Enter goes straight to the matching message."),
            ]),
            part("Read the exchange").width(480).of([
                screen("transcript-preview").cut(0, 70, 480, 518),
                says("Choose Results or press Escape to return to the same workspace and match. Editing the query brings back the list."),
            ]),
        ]),
    ])
}

fn archived() -> Part {
    section("Read an archived workspace").id("archived").of([across().gap(Space::XLarge).align(Align::Start).of([
        part("Showing all").width(872).of([
            screen("palette-archive-filter").cut(224, 70, 872, 560),
            says("Each search starts with all projects and includes archived workspaces. The archive icon marks them."),
        ]),
        part("Read only").width(1320).of([
            screen("archived-workspace"),
            says("Open the workspace by name or go straight to a matching message. Find and copy work as usual. Restore workspace takes the composer’s place."),
        ]),
    ])])
}

pub fn command_k() -> Board {
    board("Search and commands").status(Status::Ready).of([quick(), search(), narrow(), archived()])
}
