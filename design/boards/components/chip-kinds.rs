// The gallery's sheet of chips, `docs/spec/screens/chip-kinds.png`, as a board. Drawn with `--only chip-kinds`, it
// matches that picture pixel for pixel, which a test holds it to. Its widths and heights are the gallery sheet's.

use board::prelude::*;

pub fn chip_kinds() -> Board {
    board("Chips, as the gallery draws them").status(Status::Ready).of([
        says("Every kind of chip, each in every state it has, as the app draws it."),
        section("The sheet").of([
            says("The gallery's sheet of chips, at its true size."),
            stack()
                .id("chip-kinds")
                .width(562)
                .height(648)
                .fill(Color::pane())
                .ink(Color::text())
                .pad(Space::Large)
                .of([
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("File").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Read").flex(Flex::None).ink(Color::text_muted()),
                            across().align(Align::Stretch).of([frame(
                                "file",
                                look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs"),
                            )]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Folder").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Searched").flex(Flex::None).ink(Color::text_muted()),
                            across().align(Align::Stretch).of([frame(
                                "folder",
                                look::chip(ChipKind::Folder, ChipSize::Regular, "crates/protocol/"),
                            )]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Subagent").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Asked").flex(Flex::None).ink(Color::text_muted()),
                            across()
                                .align(Align::Stretch)
                                .of([frame("subagent", look::chip(ChipKind::Subagent, ChipSize::Regular, "Explore"))]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Server").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Create issue").flex(Flex::None).ink(Color::text_muted()),
                            across()
                                .align(Align::Stretch)
                                .of([frame("server", look::chip(ChipKind::Server, ChipSize::Regular, "github"))]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Site").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Fetched").flex(Flex::None).ink(Color::text_muted()),
                            across()
                                .align(Align::Stretch)
                                .of([frame("site", look::chip(ChipKind::Site, ChipSize::Regular, "docs.rs"))]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Proposal").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Proposed").flex(Flex::None).ink(Color::text_muted()),
                            across().align(Align::Stretch).of([frame(
                                "proposal",
                                look::chip(ChipKind::Proposal, ChipSize::Regular, "Holding a train"),
                            )]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Issue").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Closes").flex(Flex::None).ink(Color::text_muted()),
                            across().align(Align::Stretch).of([across().gap(Space::XSmall).of([
                                across().align(Align::Stretch).of([frame(
                                    "issue-open",
                                    look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(IssueState::Open),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "issue-done",
                                    look::chip(ChipKind::Issue, ChipSize::Regular, "#1022").state(IssueState::Done),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "issue-not-planned",
                                    look::chip(ChipKind::Issue, ChipSize::Regular, "#1023")
                                        .state(IssueState::NotPlanned),
                                )]),
                            ])]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("PullRequest").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("").flex(Flex::None).ink(Color::text_muted()),
                            across().align(Align::Stretch).of([across().gap(Space::XSmall).of([
                                across().align(Align::Stretch).of([frame(
                                    "pr-open",
                                    look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021")
                                        .state(PullRequestState::Open),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "pr-draft",
                                    look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1022")
                                        .state(PullRequestState::Draft),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "pr-queued",
                                    look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1023")
                                        .state(PullRequestState::Queued),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "pr-merged",
                                    look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1024")
                                        .state(PullRequestState::Merged),
                                )]),
                                across().align(Align::Stretch).of([frame(
                                    "pr-closed",
                                    look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1025")
                                        .state(PullRequestState::Closed),
                                )]),
                            ])]),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Its lines").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Read").flex(Flex::None).ink(Color::text_muted()),
                            frame(
                                "file-lines",
                                look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs")
                                    .lines(12, Some(40)),
                            ),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("What changed").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Edit").flex(Flex::None).ink(Color::text_muted()),
                            frame(
                                "file-changed",
                                look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs")
                                    .changed(12, 3),
                            ),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Deleted").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::Small).typeset(Type::Body).of([
                            text("Delete").flex(Flex::None).ink(Color::text_muted()),
                            frame(
                                "file-gone",
                                look::chip(ChipKind::File, ChipSize::Regular, "src/legacy.rs").gone(true),
                            ),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Not known yet")
                            .width(110)
                            .flex(Flex::None)
                            .typeset(Type::Detail)
                            .ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::XSmall).of([
                            frame("issue-unknown", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021")),
                            frame("pr-unknown", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1158")),
                        ])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Regular").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().align(Align::Stretch).of([frame(
                            "regular",
                            look::chip(ChipKind::Issue, ChipSize::Regular, "#1021")
                                .state(IssueState::Open)
                                .title("Decide how a row says it"),
                        )])]),
                    ]),
                    across().height(44).edge(Color::edge()).sides(Sides::Bottom).of([
                        text("Small").width(110).flex(Flex::None).typeset(Type::Detail).ink(Color::text_muted()),
                        stack().width(360).of([across().gap(Space::XSmall).typeset(Type::Body).of([
                            words("Writing into"),
                            across().align(Align::Stretch).of([frame(
                                "small",
                                look::chip(ChipKind::Issue, ChipSize::Small, "#1021")
                                    .state(IssueState::Open)
                                    .title("Decide how a row says it"),
                            )]),
                            words("is left."),
                        ])]),
                    ]),
                ]),
        ]),
    ])
}
