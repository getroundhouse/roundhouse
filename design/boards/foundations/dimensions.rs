// How a board draws one part across what it varies by: a dimension's values, combinations and a component's states,
// each from one line. It's for the owner to judge how the grid is set out, as #3532's part 7 has it. Every part is
// drawn from `look` as the board is drawn. The Decided entries are written by hand from the issue.

use board::prelude::*;

fn button(_: Reach) -> Part {
    frame("add", look::button("add", ButtonKind::Outlined, ControlSize::Regular, "Add").icon(Lucide::Plus))
}

// A command and the key that does it, which shows only with a pointer.
fn command(_: Reach, _: Input) -> Part {
    across()
        .gap(Space::Small)
        .of([text("New workspace").typeset(Type::Body).ink(Color::text()), frame("key", look::key(KeyKind::Capped, "cmd-n"))])
}

fn command_on(_: Combination) -> Part {
    across()
        .gap(Space::Small)
        .of([text("New workspace").typeset(Type::Body).ink(Color::text()), frame("key", look::key(KeyKind::Capped, "cmd-n"))])
}

fn pull_request(state: PullRequestState, _: Combination) -> Part {
    frame("chip", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021").state(state))
}

// As big as a large icon at each reach, as the working line draws it.
fn marked(signal: Signal, work: Work, _: Reach) -> Part {
    mark(signal).work(work).size(Size::Inline)
}

pub fn dimensions() -> Board {
    board("One part across what it varies by").status(Status::ReadyForReview).of([
        says("How a board shows one part across what it varies by, from one line of the board's file. Each section is one rule for how the grid is set out, drawn with real parts, for you to keep or change."),
        section("One list").id("one").of([
            says("One list is columns: the same part once for each value, side by side, each under its value's name. A button at a desk and on a handheld."),
            each(Reach::ALL).draws(button),
        ]),
        section("Two lists").id("two").of([
            says("Two lists are columns and rows. The columns' names are along the top and the rows' down the left, and each cell is the same part for its column and its row, at the cell's top left. A command and its key, at each reach, for a pointer and for touch. Touch shows no key."),
            each(Reach::ALL).down([Input::Pointer, Input::Touch]).draws(command),
        ]),
        section("Only real devices").id("real").of([
            says("Two dimensions make every pairing, and two of these aren't devices anyone has: a desk with touch, and a handheld with a pointer. Listing combinations, a computer and a phone, leaves them out."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Reach and input")
                    .id("pairings")
                    .of([reuse("pairings", each(Reach::ALL).down([Input::Pointer, Input::Touch]).draws(command))]),
                part("Combinations").id("combinations").of([each([Combination::COMPUTER, Combination::PHONE]).draws(command_on)]),
            ]),
        ]),
        section("Closest in the columns").id("closest").of([
            says("What's compared most closely goes in the columns, and what's compared least in a third list. A pull request's chip is compared state against state more than device against device, so its states are the columns."),
            each(PullRequestState::ALL).down([Combination::COMPUTER, Combination::PHONE]).draws(pull_request),
        ]),
        section("Three lists").id("three").of([
            says("A third list draws the grid again for each of its values, under its name. A chat's mark as it's drawn beside words, for what its agent is doing and where its pull request stands, at a desk and then on a handheld."),
            each([Signal::Idle, Signal::SettingUp, Signal::Working, Signal::Background, Signal::Failed])
                .down([Work::NoPr, Work::Draft, Work::Open, Work::Queued, Work::Merged, Work::Closed])
                .again(Reach::ALL)
                .draws(marked),
        ]),
        decided("2026-12-09", "One dimension is shown as the Type board shows its kinds: the same part once for each value.").name("One list"),
        decided(
            "2026-12-09",
            "One list is columns, and two are columns and rows. A third list draws the grid again for each of its values, under a heading. With four, the board's author picks the cases worth showing, and no grid is made.",
        )
        .name("The grid"),
        decided("2026-12-09", "A list holds a dimension's values, combinations, a question's options, or states.").name("What a list holds"),
    ])
}
