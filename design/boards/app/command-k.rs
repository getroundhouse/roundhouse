use board::prelude::*;
use client_ui::on_boards::PreviewMatch;

fn match_list(width: Width) -> Part {
    match width {
        Width::Wide => stack().width(358).of([frame("matches", client_ui::on_boards::transcript_matches())]),
        Width::Regular | Width::Compact => stack().width(212).of([frame("matches", client_ui::on_boards::transcript_matches())]),
    }
}

fn age() -> Part {
    section("Age under the match count").id("age").of([
        says("The last mention of “sidebar” could be weeks old, even in a workspace you used today. Each row shows how long ago the newest matching message was sent."),
        each([Width::Wide, Width::Regular]).draws(match_list),
    ])
}

fn match_preview(id: &'static str, preview: PreviewMatch) -> Part {
    holder(id, client_ui::on_boards::transcript_results(preview)).of([screen("transcript-groups").cut(132, 70, 1056, 610)])
}

fn stepping() -> Part {
    section("Age in the preview").id("preview").of([
        says("Cmd-G moves to the next matching message in this workspace. Its age and local time appear beside the author. The list keeps the age of the newest match."),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("The newest match is a reply").id("newest").of([match_preview("reply", PreviewMatch::Newest)]),
            part("Next match in the same workspace").id("older").of([match_preview("prompt", PreviewMatch::Older)]),
        ]),
    ])
}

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
                screen("palette-narrow").cut(0, 70, 640, 508),
                says("The palette grows to 840 points. When a row runs out of room, the branch shortens first so the title and workspace name stay readable."),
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
                says("Up and Down select a workspace. Each message counts once. Cmd-G and Cmd-Shift-G move between matches in the workspace. Enter goes to the highlighted message."),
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
    board("Search and commands").status(Status::ReadyForReview).of([
        decided(
            "2026-12-14",
            "Put the age under the match count so the two line up and more of the branch stays visible in a narrow window.",
        )
        .name("Q1 · Age of the newest match"),
        across().align(Align::Start).gap(Space::XXLarge).of([age(), stepping()]),
        quick(),
        search(),
        archived(),
    ])
}
