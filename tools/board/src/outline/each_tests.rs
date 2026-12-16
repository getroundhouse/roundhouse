//! What `each` makes: a copy of what its helper makes for each value, laid out as columns, rows and grids, and a
//! question's options as a grid's columns.

use super::tests::{no_screens, refused};
use crate::model::{BoxKind, Node, Part as Built, options_as_columns};
use crate::outline::Part;
use crate::prelude::*;

fn chip_and_its_note(_: Reach) -> Part {
    stack().id("chips").of([
        frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs")),
        note("chip", "The file it names."),
    ])
}

/// Each ID in `nodes` and what they hold, and each a note is pinned to, in order.
fn ids(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| {
            let pinned = if let Node::Note(note) = node { Some(note.on.to_string()) } else { None };
            node.id().map(ToString::to_string).into_iter().chain(pinned).chain(ids(node.children()))
        })
        .collect()
}

/// A copy's names and the IDs in it.
type Copied = (Vec<String>, Vec<String>);

/// What `each` drew in the board's first section, as the box that lays it out and each copy, in the order they're laid
/// out.
fn copies(board: Board) -> (BoxKind, Vec<Copied>) {
    let built = board.built(&no_screens()).unwrap();
    let Built::Section(section) = &built.parts[0] else { unreachable!() };
    let [Node::Box(drawn)] = section.content.as_slice() else { panic!("{:?}", section.content) };
    let copies = drawn
        .children
        .iter()
        .map(|copy| {
            let Node::For(copy) = copy else { panic!("{copy:?}") };
            (copy.names.clone(), ids(&copy.content))
        })
        .collect();
    (drawn.kind, copies)
}

#[test]
fn each_makes_what_its_helper_makes_again_for_each_value_with_the_values_name_before_each_id() {
    let (kind, copies) = copies(board("Sizes").of([section("Now").of([each(Reach::ALL).draws(chip_and_its_note)])]));

    let named =
        |name: &str| (vec![name.to_string()], ["chips", "chip", "chip"].map(|id| format!("{name}.{id}")).to_vec());
    assert_eq!(copies, [named("desk"), named("handheld")]);
    assert_eq!(kind, BoxKind::Each { columns: 2, rows: 1 });
}

#[test]
fn a_design_can_name_its_own_states_and_draw_their_values_in_order() {
    #[derive(Clone, Copy, Debug)]
    enum State {
        AtRest,
        Held,
    }
    let states = variants([State::AtRest, State::Held]);
    let cell = |state: Variant<State>| match state.value() {
        State::AtRest => stack().id("idle").of([words("Ready")]),
        State::Held => stack().id("busy").of([words("Working")]),
    };
    let (_, copies) = copies(board("Actions").of([section("Now").of([each(states).draws(cell)])]));
    assert_eq!(copies[0].1, ["at-rest.idle"]);
    assert_eq!(copies[1].1, ["held.busy"]);
}

fn key(_: Reach, _: Input) -> Part {
    frame("key", look::key(KeyKind::Capped, "cmd-k"))
}

fn issue(_: Combination, state: IssueState, _: Reach) -> Part {
    frame("issue", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(state))
}

#[test]
fn two_lists_are_a_row_of_copies_for_each_of_the_seconds_values_named_by_the_column_then_the_row() {
    let (kind, copies) = copies(
        board("Keys").of([section("Now").of([each(Reach::ALL).down([Input::Pointer, Input::Touch]).draws(key)])]),
    );

    let names: Vec<(Vec<String>, Vec<String>)> =
        [("desk", "pointer"), ("handheld", "pointer"), ("desk", "touch"), ("handheld", "touch")]
            .map(|(reach, input)| (vec![reach.into(), input.into()], vec![format!("{reach}.{input}.key")]))
            .to_vec();
    assert_eq!(copies, names);
    assert_eq!(kind, BoxKind::Each { columns: 2, rows: 2 });
}

#[test]
fn a_third_list_draws_the_grid_again_for_each_value_and_a_state_is_given_to_the_helper() {
    let board = board("Issues").of([section("Now")
        .of([each([Combination::COMPUTER, Combination::PHONE]).down(IssueState::ALL).again(Reach::ALL).draws(issue)])]);

    let (kind, copies) = copies(board);

    assert_eq!(kind, BoxKind::Each { columns: 2, rows: 3 });
    assert_eq!(copies.len(), 12);
    let first_and_last = [&copies[0], &copies[11]].map(|(names, ids)| (names.join(" "), ids.join(" ")));
    assert_eq!(
        first_and_last,
        [
            ("computer open desk".into(), "computer.open.desk.issue".into()),
            ("phone not-planned handheld".into(), "phone.not-planned.handheld.issue".into()),
        ]
    );
}

fn said_wrongly(_: Reach) -> Part {
    text("Hi").gap(Space::Small)
}

#[test]
fn what_each_makes_again_is_refused_once() {
    let found = refused(board("Sizes").of([section("Now").of([each(Reach::ALL).draws(said_wrongly)])]));

    let said: Vec<String> = found.iter().map(|refusal| refusal.problem.to_string()).collect();
    assert_eq!(said, ["`.gap(…)` doesn't go on `text(…)`. It goes on `stack`, `across`, `grid`, `panel`, `each`"]);
}

#[test]
fn each_goes_where_what_a_part_shows_goes_and_holds_only_what_its_helper_makes() {
    let line = line!() + 2;
    let board = board("Sizes").of([
        each(Reach::ALL).draws(chip_and_its_note),
        section("Now").of([each(Reach::ALL).draws(chip_and_its_note).of([text("Hi")])]),
    ]);

    let found = refused(board);

    let said: Vec<(u32, String)> =
        found.iter().map(|refusal| (refusal.at.line - line, refusal.problem.to_string())).collect();
    assert_eq!(
        said,
        [
            (
                0,
                "`each(…)` can't be in `board(…)`, which holds `says`, `section`, `question`, `note`, `decided`, \
                    `rail`, `stack`, `across`, `grid`, `panel`"
                    .to_string()
            ),
            (
                1,
                "`.of(…)` doesn't go on `each(…)`. It goes on `section`, `part`, `question`, `option`, `stack`, \
                    `across`, `grid`, `panel`, `holder`"
                    .to_string()
            ),
        ]
    );
}

fn short(_: Reach) -> Part {
    text("A")
}

fn tall(_: Reach) -> Part {
    stack().of([text("B"), text("B")])
}

fn keyed(_: Input) -> Part {
    text("C")
}

/// A board asking which of two options, holding `a` and `b`.
fn asking(a: Part, b: Part) -> Board {
    board("Q").of([question("q1", "Which").of([
        option("a", "One").of([a, cost("Little")]),
        option("b", "Two").of([b, cost("More")]),
        recommend("a", "Because."),
    ])])
}

/// What the question's options are drawn as columns for, where its options hold `a` and `b`.
fn columns_for(a: Part, b: Part) -> Option<Vec<String>> {
    let built = asking(a, b).built(&no_screens()).unwrap();
    let Built::Question(question) = &built.parts[0] else { unreachable!() };
    options_as_columns(question)
}

#[test]
fn a_questions_options_are_a_grids_columns_where_each_shows_one_each_of_the_same_list() {
    let across = columns_for(each(Reach::ALL).draws(short), each(Reach::ALL).draws(tall));
    assert_eq!(across, Some(vec!["desk".to_string(), "handheld".to_string()]));

    let more = columns_for(each(Reach::ALL).draws(short), stack().of([each(Reach::ALL).draws(tall), text("And")]));
    let one = columns_for(each(Reach::ALL).draws(short), text("B"));
    let none = columns_for(text("A"), text("B"));
    assert_eq!([more, one, none], [None, None, None]);
}

#[test]
fn options_that_each_show_each_for_different_values_are_refused() {
    let found = refused(asking(each(Reach::ALL).draws(short), each([Input::Pointer, Input::Touch]).draws(keyed)));

    let said: Vec<String> = found.iter().map(|refusal| refusal.problem.to_string()).collect();
    assert_eq!(
        said,
        [
            "option b shows `each` for `pointer`, `touch`, where the first option shows it for `desk`, `handheld`. Options \
          that each show `each` are a grid's columns, so they show it for the same values"
        ]
    );
}
