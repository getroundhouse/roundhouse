//! A board laid out as its author says, each part of it drawn alone, what `inspect` says of one, and a board drawn
//! whatever its size.

use board::outline::Checked;
use board::outline::source::{Source, check};
use board::prelude::*;
use board::{Id, RenderError, Rendered};
use image::RgbaImage;

use crate::laid_out::laid_out;

fn rendered(made: fn() -> Board, only: Option<&str>) -> Result<Rendered, RenderError> {
    board::render(Checked::new(made).unwrap(), only.map(|id| Id::new(id).unwrap()).as_ref())
}

fn drawn(made: fn() -> Board, only: Option<&str>) -> RgbaImage {
    rendered(made, only).unwrap().image
}

fn inspected(made: fn() -> Board, only: Option<&str>) -> String {
    board::inspect(Checked::new(made).unwrap(), only.map(|id| Id::new(id).unwrap()).as_ref()).unwrap()
}

#[test]
fn a_board_laid_out_by_its_author_draws_with_nothing_to_warn_of() {
    assert_eq!(check(include_str!("laid_out.rs")), Ok(Source::Board("laid_out".into())));

    let rendered = rendered(laid_out, None).unwrap();

    assert_eq!(rendered.warnings, [] as [String; 0]);
    assert!(rendered.image.width() > 2 * 560, "its two columns are side by side: {}", rendered.image.width());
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

fn every_kind_of_text() -> Board {
    let kinds = [Type::PageTitle, Type::Heading, Type::Body, Type::Detail, Type::Code, Type::Key, Type::KeyHeld];
    board("T").of([
        section("On a text").of(kinds.map(|kind| text("Set in its kind").typeset(kind))),
        section("From its box").of(kinds.map(|kind| stack().typeset(kind).of([text("Set as its box sets it")]))),
    ])
}

#[test]
fn every_kind_of_text_draws_on_a_text_and_from_its_box() {
    let said = inspected(every_kind_of_text, None);

    assert_eq!(said.matches("text \"Set in its kind\"").count(), 7, "{said}");
    assert!(said.ends_with("no warnings\n"), "{said}");
}

#[test]
fn a_section_a_question_an_option_and_a_component_are_each_drawn_alone() {
    let whole = drawn(laid_out, None);

    for id in ["now", "Q1", "palette", "search"] {
        let image = drawn(laid_out, Some(id));

        assert!(image.width() > 0 && image.width() < whole.width(), "{id}: {} wide", image.width());
        assert!(image.height() > 0 && image.height() < whole.height(), "{id}: {} tall", image.height());
    }
    assert!(matches!(rendered(laid_out, Some("nothing")), Err(RenderError::NoSuchElement(_))));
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
fn inspect_gives_each_elements_box_and_what_looks_wrong() {
    let said = inspected(laid_out_badly, None);

    assert!(said.contains("stack #target  32, "), "{said}");
    assert!(
        said.contains("note on target \"Pinned past what's beside it.\": its line crosses stack #between"),
        "{said}"
    );
    assert!(said.contains("text #tall \"Words that won't fit a box this small\": its words don't fit"), "{said}");
    let alone = inspected(laid_out_badly, Some("row"));
    assert!(alone.contains("stack #between") && !alone.contains("#tall"), "{alone}");
}

/// The gallery's sheet of chips, which is 1,124 pixels wide. A board names a picture from its own folder, which a test's
/// file isn't found by, since Cargo runs a test in its package's folder, so this one is named from the root.
fn a_picture() -> Board {
    let sheet = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/spec/screens/chip-kinds.png");
    board("T").of([section("S").of([picture(sheet).id("pic")]), note("pic", "On it.")])
}

#[test]
fn a_picture_is_as_wide_as_itself_so_its_note_lands_on_it() {
    let said = inspected(a_picture, Some("pic"));

    let line = said.lines().find(|line| line.contains("picture #pic")).unwrap();
    assert!(line.contains("  32, 182, 562 × "), "half its 1,124 pixels across: {said}");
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
    let x = image.width() - 2 * (32 + 20);
    assert!((0..image.height()).any(|y| *image.get_pixel(x, y) != ground), "the last piece is drawn");
}

/// Pieces 150 points on a side cut through the board's words and components, which must join without a seam.
#[test]
fn a_board_drawn_in_small_pieces_is_the_board_drawn_whole() {
    let whole = drawn(laid_out, None);

    let in_pieces = board::render_in_pieces(Checked::new(laid_out).unwrap(), None, 150.).unwrap().image;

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
