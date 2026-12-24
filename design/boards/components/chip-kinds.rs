// The chips' board: every kind of chip, each in every state it has, at each size, at a desk and on a handheld.
// Each list is `look`'s, drawn with `each`, so a kind, a size or a state added there is on the board at once, and its
// pictures are missing until they're accepted.

use board::prelude::*;

// A kind's chip at `size`, naming something made up. An issue's and a pull request's have no state here, so their marks
// are muted, as before it's known, and a workspace's or a chat's is an idle one's.
fn of_kind(kind: ChipKind, size: ChipSize, _: Reach) -> Part {
    match kind {
        ChipKind::File => kind_named(kind, size, "crates/protocol/src/model.rs"),
        ChipKind::Folder => kind_named(kind, size, "crates/protocol/"),
        ChipKind::Subagent => kind_named(kind, size, "Explore"),
        ChipKind::Server => kind_named(kind, size, "github"),
        ChipKind::Site => kind_named(kind, size, "docs.rs"),
        ChipKind::Proposal => kind_named(kind, size, "Holding a train"),
        ChipKind::Issue => kind_named(kind, size, "#1021"),
        ChipKind::PullRequest => kind_named(kind, size, "#1158"),
        ChipKind::WorkspaceOrChat => kind_named(kind, size, "Move the parsers"),
    }
}

fn kind_named(kind: ChipKind, size: ChipSize, names: &str) -> Part {
    alone(frame("chip", look::chip(kind, size, names)))
}

fn issue(state: IssueState, size: ChipSize, _: Reach) -> Part {
    alone(frame("issue", look::chip(ChipKind::Issue, size, "#1021").state(state)))
}

fn pull_request(state: PullRequestState, size: ChipSize, _: Reach) -> Part {
    alone(frame("pull-request", look::chip(ChipKind::PullRequest, size, "#1158").state(state)))
}

fn files(_: Reach) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        file(
            "Its lines",
            frame("lines", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").lines(12, Some(40))),
        ),
        file(
            "What changed",
            frame("changed", look::chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").changed(12, 3)),
        ),
        file("Deleted", frame("deleted", look::chip(ChipKind::File, ChipSize::Regular, "src/legacy.rs").gone(true))),
        file("In a draft", frame("removable", look::chip(ChipKind::File, ChipSize::Regular, "header.tsx").on_remove("remove", |_, _, _| {}))),
    ])
}

fn titled(size: ChipSize, _: Reach) -> Part {
    alone(frame("titled", look::chip(ChipKind::Issue, size, "#1021").state(IssueState::Open).title("Decide how a row says it")))
}

fn among_words(_: Reach) -> Part {
    across().gap(Space::XSmall).typeset(Type::Body).of([
        words("Writing into"),
        frame(
            "among-words",
            look::chip(ChipKind::Issue, ChipSize::Small, "#1021").state(IssueState::Open).title("Decide how a row says it"),
        ),
        words("is left."),
    ])
}

// A chip at its own width, rather than stretched across its column.
fn alone(chip: Part) -> Part {
    across().of([chip])
}

// A file's chip saying more of it, over a label that says what.
fn file(label: &str, chip: Part) -> Part {
    stack().gap(Space::XSmall).of([alone(chip), text(label).canvas(Canvas::Label).ink(Color::text_muted())])
}

pub fn chip_kinds() -> Board {
    board("Chips").status(Status::Ready).of([
        says("Every kind of chip, in every state it has and at each size, at a desk's sizes and a handheld's. A chip changes only with the reach it's drawn at, so these are every way it's drawn."),
        section("Every kind").id("kinds").of([stack().of([explained(
            "A mark, then what it names",
            "Each kind has its own mark. An issue's and a pull request's is muted until its state is known.",
        )
        .of([each(ChipKind::ALL).down(ChipSize::ALL).again(Reach::ALL).draws(of_kind)])])]),
        section("States").id("states").of([stack().of([
            explained("An issue's states", "GitHub's mark for each, in the colour of the pull request's state it's most like.").of([each(IssueState::ALL).down(ChipSize::ALL).again(Reach::ALL).draws(issue)]),
            explained("A pull request's states", "GitHub's mark for each, in the colour the sidebar's fan gives that work.").of([each(PullRequestState::ALL).down(ChipSize::ALL).again(Reach::ALL).draws(pull_request)]),
        ])]),
        section("What a chip says").id("says").of([stack().of([
            explained(
                "File details and actions",
                "Use a regular chip for line numbers, changes or a remove button. Keep the button visible when a long filename has to give way.",
            )
            .of([each(Reach::ALL).draws(files)]),
            explained("A title follows the number, muted", "On an issue's or a pull request's chip.").of([each(ChipSize::ALL).down(Reach::ALL).draws(titled)]),
            explained("Small among words", "Among a paragraph's words a chip is small, so it's shorter than their line.").of([each(Reach::ALL).draws(among_words)]),
        ])]),
    ])
}
