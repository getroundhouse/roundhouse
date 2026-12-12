use crate::id::Id;
use crate::model::{Length, Node, Part as Built};
use crate::outline::Part;
use crate::prelude::{
    Board, Canvas, ChipKind, ChipSize, Color, KeyKind, RowSize, Space, Status, Type, across, board, cost, decided,
    frame, grid, holder, look, note, option, question, recommend, reuse, says, screen, section, stack, text,
};
use crate::refusal::{Problem, Refusal};
use crate::screens::Screens;

pub(super) fn no_screens() -> Screens {
    Screens::in_folder("no screens")
}

pub(super) fn refused(board: Board) -> Vec<Refusal> {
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

fn logged(status: Status) -> Board {
    board("S").status(status).of([section("S").of([text("As decided")]), decided("2026-12-11", "Chosen, and why.")])
}

#[test]
fn a_ready_board_is_refused_for_an_entry_of_the_decided_log() {
    let found = refused(logged(Status::Ready));

    assert!(matches!(found.as_slice(), [Refusal { problem: Problem::DecidedOnAReadyBoard, .. }]), "{found:?}");
    assert!(logged(Status::ReadyForReview).built(&no_screens()).is_ok());
}

#[test]
fn sections_side_by_side_are_refused_and_one_under_another_are_not() {
    let two = || [section("A").of([text("a")]), section("B").of([text("b")])];
    assert!(board("S").of([across().of([stack().of(two()), question_beside()])]).built(&no_screens()).is_ok());
    assert!(board("S").of([grid(1).of(two())]).built(&no_screens()).is_ok());

    let found = refused(board("S").of([across().of(two())]));
    assert!(
        matches!(found.as_slice(), [Refusal { problem: Problem::SectionsSideBySide { within: "across" }, .. }]),
        "{found:?}"
    );
    let found = refused(board("S").of([grid(2).of([section("A").of([text("a")]), stack().of([section("B")])])]));
    assert!(matches!(found.as_slice(), [Refusal { problem: Problem::SectionsSideBySide { within: "grid" }, .. }]));
}

fn question_beside() -> Part {
    question("q1", "Q").of([
        option("a", "A").of([text("a"), cost("None.")]),
        option("b", "B").of([text("b"), cost("None.")]),
        recommend("a", "Why."),
    ])
}

#[test]
fn the_later_of_the_apps_kind_of_text_and_the_boards_is_the_one_a_text_has() {
    let board = board("S").of([section("S").of([
        text("a").typeset(Type::Detail).canvas(Canvas::Label),
        text("b").canvas(Canvas::Label).typeset(Type::Detail),
    ])]);

    let built = board.built(&no_screens()).unwrap();

    let Built::Section(section) = &built.parts[0] else { unreachable!() };
    let [Node::Text(first), Node::Text(second)] = section.content.as_slice() else { unreachable!() };
    assert!(first.style.kind.is_none() && first.style.canvas == Some(Canvas::Label));
    assert!(second.style.kind == Some(Type::Detail) && second.style.canvas.is_none());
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
