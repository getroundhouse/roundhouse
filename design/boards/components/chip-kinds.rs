// The gallery's sheet of chips, `docs/spec/screens/chip-kinds.png`, as a board. Drawn with `--only chip-kinds`, it
// matches that picture pixel for pixel, which a test holds it to. Its widths and heights are the gallery sheet's.

use board::prelude::*;

// A row of the sheet: what it shows, then `sample`.
fn row(name: &str, sample: Part) -> Part {
    across()
        .height(44)
        .edge(Color::edge())
        .sides(Sides::Bottom)
        .of([text(name).width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()), stack().width(360).of([sample])])
}

// A chip, or a kind's chips in each state, held as the gallery holds what it finds the place of.
fn placed(chips: Part) -> Part {
    across().of([across().align(Align::Stretch).of([chips])])
}

// A kind's chip in one state, among the others.
fn in_state(chip: Part) -> Part {
    across().align(Align::Stretch).of([chip])
}

pub fn chip_kinds() -> Board {
    board("Chips, as the gallery draws them").status(Status::Ready).of([
        says("Every kind of chip, each in every state it has, as the app draws it."),
        section("The sheet").of([
            says("The gallery's sheet of chips, at its true size."),
            stack().id("chip-kinds").width(542).height(648).fill(Color::pane()).ink(Color::text()).pad(Space::Large).of([
                row("File", placed(frame("file", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs")))),
                row("Folder", placed(frame("folder", look::chip(ChipKind::Folder, ChipSize::Regular, "crates/protocol/")))),
                row("Subagent", placed(frame("subagent", look::chip(ChipKind::Subagent, ChipSize::Regular, "Explore")))),
                row("Server", placed(frame("server", look::chip(ChipKind::Server, ChipSize::Regular, "github")))),
                row("Site", placed(frame("site", look::chip(ChipKind::Site, ChipSize::Regular, "docs.rs")))),
                row("Proposal", placed(frame("proposal", look::chip(ChipKind::Proposal, ChipSize::Regular, "Holding a train")))),
                row(
                    "Issue",
                    placed(across().gap(Space::XSmall).of([
                        in_state(frame("issue-open", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(IssueState::Open))),
                        in_state(frame("issue-done", look::chip(ChipKind::Issue, ChipSize::Regular, "#1022").state(IssueState::Done))),
                        in_state(frame("issue-not-planned", look::chip(ChipKind::Issue, ChipSize::Regular, "#1023").state(IssueState::NotPlanned))),
                    ])),
                ),
                row(
                    "PullRequest",
                    placed(across().gap(Space::XSmall).of([
                        in_state(frame("pr-open", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021").state(PullRequestState::Open))),
                        in_state(frame("pr-draft", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1022").state(PullRequestState::Draft))),
                        in_state(frame("pr-queued", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1023").state(PullRequestState::Queued))),
                        in_state(frame("pr-merged", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1024").state(PullRequestState::Merged))),
                        in_state(frame("pr-closed", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1025").state(PullRequestState::Closed))),
                    ])),
                ),
                row(
                    "Its lines",
                    across().of([frame("file-lines", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").lines(12, Some(40)))]),
                ),
                row(
                    "What changed",
                    across().of([frame("file-changed", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").changed(12, 3))]),
                ),
                row("Deleted", across().of([frame("file-gone", look::chip(ChipKind::File, ChipSize::Regular, "src/legacy.rs").gone(true))])),
                row(
                    "Not known yet",
                    across().gap(Space::XSmall).of([
                        frame("issue-unknown", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021")),
                        frame("pr-unknown", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1158")),
                    ]),
                ),
                row(
                    "Regular",
                    across().align(Align::Stretch).of([frame(
                        "regular",
                        look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(IssueState::Open).title("Decide how a row says it"),
                    )]),
                ),
                row(
                    "Small",
                    across().gap(Space::XSmall).typeset(Type::Body).of([
                        words("Writing into"),
                        across().align(Align::Stretch).of([frame(
                            "small",
                            look::chip(ChipKind::Issue, ChipSize::Small, "#1021").state(IssueState::Open).title("Decide how a row says it"),
                        )]),
                        words("is left."),
                    ]),
                ),
            ]),
        ]),
    ])
}
