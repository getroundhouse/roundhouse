//! A board laid out as its author says, each part of it drawn alone, what its outline says of one, and a board drawn
//! whatever its size.

use board::outline::Checked;
use board::outline::source::{Source, check};
use board::prelude::*;
use board::{Id, RenderError, Rendered, Screens};
use image::RgbaImage;

use crate::laid_out::laid_out;

/// A board that shows none of the gallery's screens, checked.
pub(crate) fn checked(made: fn() -> Board) -> Checked {
    Checked::new(made, &Screens::in_folder("no screens")).unwrap()
}

fn rendered(made: fn() -> Board, only: Option<&str>) -> Result<Rendered, RenderError> {
    board::render(&checked(made), only.map(|id| Id::new(id).unwrap()).as_ref())
}

fn drawn(made: fn() -> Board, only: Option<&str>) -> RgbaImage {
    rendered(made, only).unwrap().image
}

fn outlined(made: fn() -> Board, only: Option<&str>) -> String {
    board::outlined(&checked(made), only.map(|id| Id::new(id).unwrap()).as_ref()).unwrap()
}

#[test]
fn a_board_laid_out_by_its_author_draws_with_nothing_to_warn_of() {
    assert_eq!(check(include_str!("laid_out.rs")), Ok(Source::Board("laid_out".into())));

    let rendered = rendered(laid_out, None).unwrap();

    assert_eq!(rendered.warnings, []);
    assert!(rendered.image.width() > 2 * 1000, "its two columns are side by side: {}", rendered.image.width());
}

const VALUES: [&str; 15] = [
    "colours",
    "greys",
    "text-colours",
    "tints",
    "washes",
    "strengths",
    "spaces",
    "corners",
    "kinds-of-text",
    "code-lines",
    "controls",
    "heights",
    "icons",
    "durations",
    "curve",
];

fn every_value() -> Board {
    board("V").of([section("Values").of([
        frame("colours", values::colours()),
        frame("greys", values::greys()),
        frame("text-colours", values::text_colours()),
        frame("tints", values::tints()),
        frame("washes", values::washes()),
        frame("strengths", values::strengths()),
        frame("spaces", values::spaces()),
        frame("corners", values::corners()),
        frame("kinds-of-text", values::kinds_of_text()),
        frame("code-lines", values::code_lines()),
        frame("controls", values::controls()),
        frame("heights", values::heights()),
        frame("icons", values::icons()),
        frame("durations", values::durations()),
        frame("curve", values::curve()),
    ])])
}

#[test]
fn every_value_of_a_foundation_is_drawn_from_look_with_nothing_to_warn_of() {
    let rendered = rendered(every_value, None).unwrap();

    assert_eq!(rendered.warnings, []);
    for id in VALUES {
        let (width, height) = rendered.size_of(&Id::new(id).unwrap()).unwrap_or_else(|| panic!("{id} wasn't placed"));
        // Drawn with something in it: one row of a table, such as the washes' only one, is 56 pixels tall.
        assert!(width > 100 && height >= 56, "{id}: {width} by {height}");
    }
}

fn four_options() -> Board {
    let choice = |id: &str, title: &str| {
        let costly = "A cost long enough to run past an option's least width if nothing wrapped it, twice over.";
        option(id, title).of([text(title), cost(costly)])
    };
    board("T").of([
        section("S").of([text("Now")]),
        question("q", "Q").of([
            choice("o1", "Option 1"),
            choice("o2", "Option 2"),
            choice("o3", "Option 3"),
            choice("o4", "Option 4"),
            recommend("o1", "Why."),
        ]),
    ])
}

#[test]
fn a_board_that_doesnt_say_is_one_column_however_many_options_it_has() {
    let image = drawn(four_options, None);

    // Head, section and question one under another, the rail beside them, and every cost wrapped.
    assert!(image.width() < 2 * 1100, "{} pixels wide", image.width());
    assert!(image.height() > image.width(), "{} by {}", image.width(), image.height());
}

fn settled() -> Board {
    board("T").status(Status::Ready).of([section("S").of([text("As it was decided")])])
}

fn being_designed() -> Board {
    board("T").of([section("S").of([text("As it's proposed")])])
}

fn has_a_rail(outline: &str) -> bool {
    outline.lines().any(|line| line.trim_start().starts_with("rail "))
}

#[test]
fn a_ready_board_with_nothing_open_has_no_rail() {
    assert!(!has_a_rail(&outlined(settled, None)), "{}", outlined(settled, None));
    assert!(has_a_rail(&outlined(being_designed, None)), "{}", outlined(being_designed, None));
}

fn every_kind_of_text() -> Board {
    let kinds = [Type::PageTitle, Type::Heading, Type::Body, Type::Detail, Type::Code, Type::Key, Type::KeyHeld];
    board("T").of([
        section("On a text").of(kinds.map(|kind| text("Set in its kind").typeset(kind))),
        section("From its box").of(kinds.map(|kind| stack().typeset(kind).of([text("Set as its box sets it")]))),
    ])
}

#[test]
fn every_kind_of_text_draws_on_a_text_and_from_its_box() {
    let said = outlined(every_kind_of_text, None);

    assert_eq!(said.matches("text \"Set in its kind\"").count(), 7, "{said}");
    assert!(!said.contains("! "), "{said}");
}

#[test]
fn a_section_a_question_an_option_and_a_component_are_each_drawn_alone() {
    let whole = drawn(laid_out, None);

    for id in ["now", "Q1", "palette", "search"] {
        let image = drawn(laid_out, Some(id));

        assert!(image.width() > 0 && image.width() < whole.width(), "{id}: {} wide", image.width());
        assert!(image.height() > 0 && image.height() < whole.height(), "{id}: {} tall", image.height());
    }
    assert!(matches!(rendered(laid_out, Some("nothing")), Err(RenderError::NoSuchElement { .. })));
}

fn laid_out_badly() -> Board {
    let small = |id: &str| stack().id(id).width(40).height(20).fill(Color::raised());
    board("T").of([
        section("S").of([
            across().id("row").gap(Space::Small).of([small("target"), small("between")]),
            stack()
                .width(40)
                .height(10)
                .of([text("Words that won't fit a box this small").id("tall").width(40).height(10)]),
        ]),
        note("target", "Pinned past what's beside it."),
    ])
}

#[test]
fn the_outline_gives_each_elements_box_and_sets_what_looks_wrong_under_it() {
    let said = outlined(laid_out_badly, None);

    let lines: Vec<&str> = said.lines().collect();
    assert!(lines[0].starts_with("board \"T\"  0, 0, "), "{said}");
    let after = |start: &str| {
        let at = lines.iter().position(|line| line.trim_start().starts_with(start)).unwrap_or_else(|| panic!("{said}"));
        (lines[at], lines[at + 1])
    };
    // Each line is indented two spaces more than what holds it, and a warning two more than what it's about.
    assert!(after("stack #target").0.starts_with("      stack #target  464, "), "{said}");
    assert_eq!(
        after("note on target").1,
        "    ! has a line that crosses stack #between. Write the note beside what it's pinned to",
        "{said}"
    );
    assert!(after("text #tall").1.starts_with("        ! has words that don't fit its box, and run "), "{said}");
    let alone = outlined(laid_out_badly, Some("row"));
    assert!(alone.starts_with("across #row  464, ") && !alone.contains("#tall"), "{alone}");
    assert!(alone.contains("\n  stack #between  512, "), "{alone}");
}

#[test]
fn a_drawing_warns_of_what_looks_wrong_in_what_it_shows() {
    let whole: Vec<String> = rendered(laid_out_badly, None).unwrap().warnings.iter().map(ToString::to_string).collect();
    let row = rendered(laid_out_badly, Some("row")).unwrap().warnings;

    assert!(
        whole.iter().any(|warning| warning.starts_with("text #tall \"Words that won't fit a box this small\" has"))
    );
    assert_eq!(row, []);
}

fn wider_than_a_piece() -> Board {
    let wide = stack().width(9000).height(40).fill(Color::raised());
    let last = stack().width(40).height(40).fill(Color::done());
    board("T").of([section("S").of([across().of([wide, last])])])
}

/// Wider than the largest picture the GPU draws at once, so it's drawn in pieces.
#[test]
fn a_board_wider_than_a_piece_is_drawn_in_pieces_and_joined() {
    let image = drawn(wider_than_a_piece, None);

    assert!(image.width() > 2 * 9000, "{}", image.width());
    let ground = *image.get_pixel(2, 2);
    // Half the last box in from the board's margin.
    let x = image.width() - 2 * (64 + 20);
    assert!((0..image.height()).any(|y| *image.get_pixel(x, y) != ground), "the last piece is drawn");
}

/// Pieces 400 points on a side cut through the board's words and components on both axes, which must join without a
/// seam.
#[test]
fn a_board_drawn_in_small_pieces_is_the_board_drawn_whole() {
    let whole = drawn(laid_out, None);

    let in_pieces = board::render_in_pieces(&checked(laid_out), None, 400.0).unwrap().image;

    assert!(whole.width() > 2 * 400 && whole.height() > 2 * 400, "board must span pieces on both axes");
    assert_eq!(in_pieces.dimensions(), whole.dimensions());
    assert!(in_pieces == whole, "the pieces don't join into the board drawn whole");
}

fn bigger_than_the_largest() -> Board {
    board("T").of([section("S").of([stack().width(16_400).height(40).fill(Color::raised())])])
}

#[test]
fn a_board_bigger_than_the_largest_is_refused() {
    let refused = rendered(bigger_than_the_largest, None).err();

    assert!(matches!(refused, Some(RenderError::TooBig { .. })), "{refused:?}");
}

fn sections_side_by_side() -> Board {
    board("T").of([grid(2).of([
        section("A").id("a").of([text("What A holds").id("held")]),
        section("B").id("b").of([text("What B holds")]),
    ])])
}

fn a_section_alone() -> Board {
    board("T").of([section("A").id("a").of([text("What A holds").id("held")])])
}

/// Where the outline puts the element its line starts with, and how wide and tall it is, in points.
fn boxed(outline: &str, start: &str) -> [f32; 4] {
    let line = outline.lines().find(|line| line.trim_start().starts_with(start)).unwrap_or_else(|| panic!("{outline}"));
    let numbers: Vec<f32> = line
        .rsplit("  ")
        .next()
        .unwrap()
        .split([',', '×'])
        .map(str::trim)
        .map(|number| number.parse().unwrap_or_else(|_| panic!("{line}")))
        .collect();
    numbers.try_into().unwrap_or_else(|_| panic!("{line}"))
}

#[test]
fn a_section_beside_another_is_named_over_what_it_holds_and_one_alone_beside_it() {
    let said = outlined(sections_side_by_side, None);
    let ([a_x, a_y, a_width, _], [b_x, b_y, ..]) = (boxed(&said, "section #a"), boxed(&said, "section #b"));
    let [held_x, held_y, ..] = boxed(&said, "text #held");

    assert_eq!(held_x, a_x, "{said}");
    assert!(held_y > a_y + 40.0, "{said}");
    assert_eq!(b_y, a_y, "{said}");
    assert_eq!(b_x - (a_x + a_width), 192.0, "{said}");
    let drawn_alone = outlined(sections_side_by_side, Some("a"));
    let ([a_x, ..], [held_x, ..]) = (boxed(&drawn_alone, "section #a"), boxed(&drawn_alone, "text #held"));
    assert_eq!(held_x, a_x, "drawn alone as it's drawn on the board: {drawn_alone}");

    let alone = outlined(a_section_alone, None);
    let ([a_x, a_y, ..], [held_x, held_y, ..]) = (boxed(&alone, "section #a"), boxed(&alone, "text #held"));
    assert_eq!(held_x - a_x, 400.0, "{alone}");
    assert!(held_y - a_y < 40.0, "{alone}");
}
