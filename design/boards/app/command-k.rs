use board::prelude::*;

fn quick() -> Part {
    section("Switch workspaces and run commands").id("quick").of([
        says("Press Cmd-K and Enter to return to the workspace you just left. Type a name, a title, a branch or a pull request number to find a workspace on this hub."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Cmd-K").width(640).of([screen("command-palette").cut(340, 70, 640, 600)]),
            part("Workspaces and commands").width(640).of([
                screen("palette-workspaces").cut(340, 70, 640, 416),
                says("Active workspaces come first. Within each set, exact names, branches and PR numbers come before partial matches. Recency breaks ties."),
            ]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("An exact command").width(640).of([
                screen("palette-exact").cut(340, 70, 640, 348),
                says("Type new workspace and press Enter to open the creation dialog. An exact command comes before a partial workspace match."),
            ]),
            part("Commands only").width(640).of([
                screen("palette-commands").cut(340, 70, 640, 310),
                says("Start with > to see the commands available here, including Settings."),
            ]),
        ]),
    ])
}

fn search() -> Part {
    section("From the palette to transcripts").id("entry").of([
        says("Choose Search transcripts or press Cmd-Enter to keep the words and both filters. Escape brings back the selection in the palette. Cmd-Shift-F and Search in the sidebar open transcript search directly."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Search the hub").width(944).of([screen("transcript-start").cut(188, 70, 944, 580)]),
            part("Read the exchange").width(944).of([
                screen("transcript-groups").cut(188, 70, 944, 610),
                says("Up and Down select a workspace. Each message counts once. Cmd-G and Cmd-Shift-G move between matches in the workspace. Enter goes to the highlighted message."),
            ]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("No quick match").width(640).of([
                screen("palette-no-workspace").cut(340, 70, 640, 240),
                says("Search transcripts stays below the scrolling results. When nothing else matches, Enter takes you there."),
            ]),
            part("A phrase in a prompt").width(944).of([screen("transcript-search").cut(188, 70, 944, 610)]),
        ]),
    ])
}

fn archived() -> Part {
    section("Read an archived workspace").id("archived").of([across().gap(Space::XLarge).align(Align::Start).of([
        part("Showing all").width(640).of([
            screen("palette-archive-filter").cut(340, 70, 640, 416),
            says("Each search starts with all projects and includes archived workspaces. The archive icon marks them."),
        ]),
        part("Read only").width(1320).of([
            screen("archived-workspace"),
            says("Open the workspace by name or go straight to a matching message. Find and copy work as usual. Restore workspace takes the composer’s place."),
        ]),
    ])])
}

pub fn command_k() -> Board {
    board("Search and commands").status(Status::ReadyForReview).of([quick(), search(), archived()])
}
