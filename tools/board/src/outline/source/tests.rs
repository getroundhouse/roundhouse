use super::{Code, Source, check};
use crate::refusal::{Place, Problem};

/// A board's file, with `body` as its function's.
fn board_with(body: &str) -> String {
    format!("//! A board.\n\nuse board::prelude::*;\n\npub fn search() -> Board {{\n{body}\n}}\n")
}

/// Each refusal, by what it refuses and the line it's on.
fn refused(source: &str) -> Vec<(Code, u32)> {
    check(source)
        .unwrap_err()
        .into_iter()
        .map(|refusal| {
            let Problem::Code(code) = refusal.problem else { panic!("{:?}", refusal.problem) };
            (code, refusal.at.line)
        })
        .collect()
}

#[test]
fn a_board_of_calls_arrays_paths_and_literals_passes_and_names_its_function() {
    let source = board_with(
        r##"    board("Search").of([
        section("Now").of([
            stack().width(Length::Fill).gap(Space::Small).of([
                text("2 of 14").typeset(Type::Detail).ink(Color::text_faint()),
                frame("search", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(IssueState::Open)),
            ]),
        ]),
    ])"##,
    );

    assert_eq!(check(&source), Ok(Source::Board("search".into())));
}

#[test]
fn what_would_make_a_board_code_is_refused_on_its_line() {
    let source = board_with(
        r#"    let row = text("Hi");
    board("Search").of([
        section("Now").of([
            row,
            stack().gap(px(4.)).fill(rgb(0xeee6e1)).of(STATES.iter().map(|state| text(*state))),
            if wide { text("Wide") } else { text("Narrow") },
            match size { _ => text("Any") },
            text(format!("{} of {}", 2, 14)),
            gpui_kit::div(),
            Hsla { h: 0., s: 0., l: 0., a: 1. },
        ]),
    ])"#,
    );

    let found = refused(&source);

    assert_eq!(
        found,
        [
            (Code::Let, 6),
            (Code::NotHeld, 10),
            (Code::Size("px".into()), 10),
            (Code::ColourValue("rgb".into()), 10),
            (Code::Closure, 10),
            (Code::If, 11),
            (Code::Match, 12),
            (Code::Macro("format".into()), 13),
            (Code::Kit("gpui_kit".into()), 14),
            (Code::ColourValue("Hsla".into()), 15),
        ]
    );
}

#[test]
fn a_board_file_holds_use_lines_the_board_and_helpers_that_make_parts() {
    let source = "use gpui_kit::px;\nconst GAP: Space = Space::Small;\n\npub fn search() -> Board {\n    board(\"S\")\n}\n\nfn row() -> String {\n    text(\"Hi\")\n}\n";

    let found = refused(source);

    assert_eq!(
        found,
        [(Code::Kit("gpui_kit".into()), 1), (Code::Item("a `const`"), 2), (Code::Helper("row".into()), 8)]
    );
}

#[test]
fn a_helper_takes_parameters_and_makes_a_part_with_no_control_flow() {
    let helpers = "fn row(name: &str, chosen: bool) -> Part {\n    holder(name, look::list_row(\"row\", RowSize::Regular).chosen(chosen)).of([text(name)])\n}\n\nfn two() -> Part {\n    stack().of([row(\"a\", true), row(\"b\", false)])\n}\n";
    let fine = format!("{}\n{helpers}", board_with("    board(\"S\").of([section(\"N\").of([two()])])"));
    assert_eq!(check(&fine), Ok(Source::Board("search".into())));

    let branching = format!(
        "{}\nfn row(wide: bool) -> Part {{\n    if wide {{ text(\"W\") }} else {{ text(\"N\") }}\n}}\n",
        board_with("    board(\"S\")")
    );
    assert_eq!(refused(&branching), [(Code::If, 10)]);

    let round = format!(
        "{}\nfn a() -> Part {{\n    stack().of([b()])\n}}\n\nfn b() -> Part {{\n    stack().of([a()])\n}}\n",
        board_with("    board(\"S\")")
    );
    assert_eq!(refused(&round), [(Code::CallsItself("a".into()), 9), (Code::CallsItself("b".into()), 13)]);

    let given_to_each = format!(
        "{}
fn a(_: Reach) -> Part {{
    each(Reach::ALL).draws(a)
}}
",
        board_with("    board(\"S\")")
    );
    assert_eq!(refused(&given_to_each), [(Code::CallsItself("a".into()), 9)]);
}

#[test]
fn a_helper_matches_on_a_parameter_with_each_case_written_out() {
    let named = "fn named(kind: ChipKind, size: ChipSize) -> Part {\n    match kind {\n        ChipKind::File | ChipKind::Folder => frame(\"path\", look::chip(kind, size, \"model.rs\")),\n        ChipKind::Issue => text(\"#1021\"),\n    }\n}\n";
    let fine = format!("{}\n{named}", board_with("    board(\"S\")"));
    assert_eq!(check(&fine), Ok(Source::Board("search".into())));

    let taking_the_rest = format!(
        "{}
fn a(kind: ChipKind) -> Part {{
    match Reach::Desk {{
        Reach::Desk => text(\"A\"),
        _ => text(\"B\"),
    }}
}}

fn b(kind: ChipKind) -> Part {{
    match kind {{
        ChipKind::File if true => text(\"A\"),
        rest => {{ text(\"B\") }}
    }}
}}
",
        board_with("    board(\"S\")")
    );
    assert_eq!(
        refused(&taking_the_rest),
        [
            (Code::MatchOn, 10),
            (Code::CatchAll, 12),
            (Code::CatchAll, 18),
            (Code::CatchAll, 19),
            (Code::Other("blocks, `{ … }`"), 19),
        ]
    );

    let in_the_board = board_with("    match Reach::Desk { Reach::Desk => board(\"S\") }");
    assert_eq!(refused(&in_the_board), [(Code::Match, 6)]);

    let round = format!(
        "{}\nfn a(kind: ChipKind) -> Part {{\n    match kind {{\n        ChipKind::File => a(kind),\n    }}\n}}\n",
        board_with("    board(\"S\")")
    );
    assert_eq!(refused(&round), [(Code::CallsItself("a".into()), 9)]);
}

#[test]
fn the_board_function_is_one_expression_and_takes_nothing() {
    let repeated = board_with("    for state in STATES {}\n    board(\"S\")");
    let taking = "pub fn search(wide: bool) -> Board {\n    board(\"S\")\n}\n";
    let none = "use board::prelude::*;\n";

    assert_eq!(refused(&repeated), [(Code::Repeats("for"), 6)]);
    assert_eq!(refused(taking), [(Code::Signature, 1)]);
    assert_eq!(refused(none), [(Code::NoBoard, 1)]);
}

#[test]
fn a_method_is_said_of_a_part_and_of_holds_the_parts_written_out() {
    let source = board_with(
        r#"    board("Search").of([section("Now").of([
        frame("r", look::list_row("r", RowSize::Regular).indent(44.0.into())),
        stack().of([Signal::Idle, Signal::Failed].map(mark)),
        frame("s", look::list_row("s", RowSize::Regular).indent(Space::Small.size())),
        frame("t", look::list_row("t", RowSize::Regular).indent(From::from(44.0))),
    ])])"#,
    );

    let found = refused(&source);

    let into = Code::Conversion("into".into());
    assert_eq!(
        found,
        [
            (Code::OnAValue, 7),
            (into, 7),
            (Code::NotHeld, 8),
            (Code::OnAValue, 8),
            (Code::Conversion("from".into()), 10)
        ]
    );
}

#[test]
fn a_refusal_says_its_line_and_column_counting_from_one() {
    let source = board_with("    let row = text(\"Hi\");\n    board(\"S\")");

    let at = check(&source).unwrap_err()[0].at;

    assert_eq!(at, Place { line: 6, column: 5 });
}

#[test]
fn source_that_doesnt_parse_is_left_to_rustc() {
    assert_eq!(check("pub fn search() -> Board { board(\"S\").of([ }"), Ok(Source::Unparsed));
}
