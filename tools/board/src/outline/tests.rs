use crate::id::Id;
use crate::model::{BoxKind, Length, Node, Part as Built, options_as_columns};
use crate::outline::Part;
use crate::prelude::{
    Board, ChipKind, ChipSize, Color, Combination, Input, IssueState, KeyKind, Reach, RowSize, Space, Type, across,
    board, cost, decided, each, frame, holder, look, note, option, question, recommend, reuse, says, screen, section,
    stack, text,
};
use crate::refusal::{Problem, Refusal};
use crate::screens::Screens;

fn no_screens() -> Screens {
    Screens::in_folder("no screens")
}

fn refused(board: Board) -> Vec<Refusal> {
    board.built(&no_screens()).unwrap_err()
}

fn question_of_two() -> Part {
    question("q1", "Which").of([
        says("Between two."),
        option("a", "One").of([text("A"), cost("Little")]),
        option("b", "Two").of([text("B"), cost("More")]),
        recommend("a", "Because."),
    ])
}

fn row(name: &str) -> Part {
    stack().id("box").of([holder("row", look::list_row("row", RowSize::Regular)).of([text(name)])])
}

#[test]
fn a_board_is_put_together_from_its_parts() {
    let board = board("Search").of([
        says("What it's for."),
        section("Now").of([
            says("As built."),
            across().gap(Space::Small).of([text("Hi").typeset(Type::Body).ink(Color::text_muted())]),
        ]),
        question_of_two(),
        note("a", "Why."),
        decided("2026-11-28", "Names only.").name("What search finds"),
    ]);

    let built = board.built(&no_screens()).unwrap();

    assert_eq!(
        (built.title.as_str(), built.says.as_ref().map(|says| says.words.as_str())),
        ("Search", Some("What it's for."))
    );
    assert!(matches!(
        built.parts.as_slice(),
        [Built::Section(_), Built::Question(_), Built::Note(_), Built::Decided(_)]
    ));
    let Built::Section(section) = &built.parts[0] else { unreachable!() };
    assert_eq!(section.says.as_ref().map(|says| says.words.as_str()), Some("As built."));
    assert!(matches!(section.content.as_slice(), [Node::Box(boxed)] if boxed.layout.gap == Some(Space::Small)));
    let Built::Question(question) = &built.parts[1] else { unreachable!() };
    assert_eq!(
        (question.says.as_ref().map(|says| says.words.as_str()), question.options.len()),
        (Some("Between two."), 2)
    );
}

#[test]
fn what_a_part_cant_hold_or_take_is_refused_where_its_written() {
    let line = line!() + 1;
    let board = board("Search").of([section("Now").of([
        option("a", "One"),
        text("Hi").gap(Space::Small),
        stack().width(0),
        frame("key", look::key(KeyKind::Capped, "cmd-k")).of([text("K")]),
        text("Fine").id("not an id"),
    ])]);

    let found = refused(board);

    let said: Vec<(u32, u32, String)> =
        found.iter().map(|refusal| (refusal.at.line - line, refusal.at.column, refusal.problem.to_string())).collect();
    assert_eq!(
        said,
        [
            (
                1,
                9,
                "`option(…)` can't be in `section(…)`, which holds `says`, `part`, `screen`, `stack`, `across`, \
                    `grid`, `panel`, `each`, `text`, `icon`, `shape`, `mark`, `frame`, `holder`, `words`, `note`"
                    .to_string()
            ),
            (
                2,
                20,
                "`.gap(…)` doesn't go on `text(…)`. It goes on `stack`, `across`, `grid`, `panel`, `each`".to_string()
            ),
            (3, 17, "`.width(…)` takes a whole number of points more than 0".to_string()),
            (
                4,
                59,
                "`.of(…)` doesn't go on `frame(…)`. It goes on `section`, `part`, `question`, `option`, `stack`, \
                     `across`, `grid`, `panel`, `holder`"
                    .to_string()
            ),
            (5, 22, "`.id(…)` takes an ID, of letters, digits, `-`, `_` and `.`, not `not an id`".to_string()),
        ]
    );
}

#[test]
fn what_the_check_finds_is_placed_where_its_part_was_written() {
    let line = line!() + 2;
    let board = board("Search").of([
        section("Now").of([frame("chip", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021"))]),
        question("q1", "Which").of([option("a", "One").of([cost("Little")])]),
        note("chipp", "Why."),
    ]);

    let found = refused(board);

    let said: Vec<(u32, String)> =
        found.iter().map(|refusal| (refusal.at.line - line, refusal.problem.to_string())).collect();
    assert_eq!(
        said,
        [
            (1, "question q1 has 1 options, and has two to four".to_string()),
            (1, "question q1 needs a `recommend(\"…\", \"…\")` naming the option it recommends, and why".to_string()),
            (2, "`note(…)` names chipp, which nothing here has. Did you mean `chip`?".to_string()),
        ]
    );
}

#[test]
fn a_width_is_a_token_or_a_whole_number_of_points() {
    let board = board("S").of([section("S").of([stack().width(Length::Fill).height(44)])]);

    let built = board.built(&no_screens()).unwrap();

    let Built::Section(section) = &built.parts[0] else { unreachable!() };
    let [Node::Box(boxed)] = section.content.as_slice() else { unreachable!() };
    assert_eq!(boxed.sizing.width, Some(Length::Fill));
    assert_eq!(boxed.sizing.height.and_then(Length::points).map(f32::from), Some(44.0));
    assert_eq!(boxed.id, None::<Id>);
}

#[test]
fn a_reused_part_has_its_own_ids_each_time_its_used() {
    let board = board("Search").of([
        section("Now").of([reuse("euston", row("Euston")), reuse("york", row("York"))]),
        note("york.row", "The second."),
    ]);

    let built = board.built(&no_screens()).unwrap();

    let Built::Section(section) = &built.parts[0] else { unreachable!() };
    let ids: Vec<String> = section.content.iter().map(|node| node.id().unwrap().to_string()).collect();
    assert_eq!(ids, ["euston.box", "york.box"]);
}

#[test]
fn a_part_used_twice_without_reuse_is_refused_for_its_ids() {
    let board = board("Search").of([section("Now").of([row("Euston"), row("York")])]);

    let found = refused(board);

    let said = found[0].problem.to_string();
    assert!(said.contains("reuse(\"…\", …)"), "{said}");
}

#[test]
fn a_screen_is_one_the_gallery_has_by_name_whether_or_not_its_image_is_fetched() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("phone")).unwrap();
    for file in ["request-failed.png", "retrying.png", "phone/chat.png"] {
        // What Git LFS leaves where a checkout hasn't fetched an image.
        std::fs::write(folder.path().join(file), "version https://git-lfs.github.com/spec/v1\n").unwrap();
    }
    let line = line!() + 2;
    let board = board("Search").of([section("Now").of([
        screen("request-failed").id("now"),
        screen("phone/chat").cut(0, 62, 402, 200),
        screen("reqest-failed"),
        screen("chat"),
        screen("retrying").cut(0, 0, 0, 40),
        text("Hi").cut(0, 0, 40, 40),
        screen("retrying").window().ring(0, 0, 40, 0),
        text("Hi").ring(0, 0, 40, 40),
        screen("phone/chat").window(),
        screen("added-by-it").built("red"),
        screen("retrying").built("not a name"),
    ])]);

    let found = board.built(&Screens::in_folder(folder.path())).unwrap_err();

    let said: Vec<(u32, Problem)> =
        found.into_iter().map(|refusal| (refusal.at.line - line, refusal.problem)).collect();
    assert_eq!(
        said,
        [
            (4, Problem::EmptyCut),
            (5, Problem::NotFor { method: "cut", part: "text", goes_on: &["screen"] }),
            (6, Problem::EmptyRing),
            (7, Problem::NotFor { method: "ring", part: "text", goes_on: &["screen"] }),
            (10, Problem::NotAnId { given_to: ".built", value: "not a name".into() }),
            (2, Problem::NoSuchScreen { name: "reqest-failed".into(), nearest: vec!["request-failed".into()] }),
            (3, Problem::NoSuchScreen { name: "chat".into(), nearest: Vec::new() }),
            (8, Problem::OnlyTheDesktops { name: "phone/chat".into() }),
        ]
    );
}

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
