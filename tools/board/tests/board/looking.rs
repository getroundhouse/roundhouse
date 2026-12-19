//! What an agent looks with in place of a picture of the whole board: one part where it is, the whole board shrunk
//! and marked, parts side by side, and what changed since the last picture. And each component a board frames, cut
//! from where it is, as a test of its pictures compares them.

use board::prelude::*;
use board::{Id, READ_WHOLE, RenderError};
use image::{DynamicImage, Rgba, RgbaImage, imageops};

use crate::laid_out::laid_out;
use crate::layout::checked;

fn id(id: &str) -> Id {
    Id::new(id).unwrap()
}

/// An element's left, top, width and height in points, from its line of the outline.
fn at(outline: &str, element: &str) -> [f32; 4] {
    let line = outline.lines().find(|line| line.trim_start().starts_with(element)).unwrap();
    let (_, at) = line.rsplit_once("  ").unwrap();
    let numbers: Vec<f32> = at.split([',', '×']).map(|number| number.trim().parse().unwrap()).collect();
    numbers[..].try_into().unwrap_or_else(|_| panic!("{line}"))
}

/// An element's left, top, right and bottom in the board's picture, at two pixels to a point, taken out to whole
/// pixels.
fn pixels(outline: &str, element: &str) -> (u32, u32, u32, u32) {
    let [left, top, width, height] = at(outline, element);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole pixels inside a small board")]
    let whole = |pixels: f32| pixels as u32;
    let (before, after) = (|points: f32| whole((points * 2.0).floor()), |points: f32| whole((points * 2.0).ceil()));
    (before(left), before(top), after(left + width), after(top + height))
}

#[test]
fn look_is_the_boards_picture_round_one_element_at_its_true_size() {
    let board = checked(laid_out);
    let whole = board::render(&board, None).unwrap().image;
    let (left, top, right, bottom) = pixels(&board::outlined(&board, None).unwrap(), "across #search-field");

    let looked = board::look(&board, &id("search-field")).unwrap();

    // 32 points of what's round it on each side, at two pixels to a point.
    let (left, top) = (left - 64, top - 64);
    let round_it = imageops::crop_imm(&whole, left, top, right + 64 - left, bottom + 64 - top).to_image();
    assert_eq!(looked.image.dimensions(), round_it.dimensions());
    assert!(looked.image == round_it, "it isn't that part of the board's picture");
    assert_eq!(looked.scale, 1.0);
}

fn held_by_a_component() -> Board {
    board("T").of([section("S").of([holder("row", look::list_row("row", RowSize::Regular)).of([text("Hi").id("in")])])])
}

#[test]
fn look_names_what_an_element_holds_and_refuses_one_a_component_draws() {
    let question = board::look(&checked(laid_out), &id("Q1")).unwrap();
    let inside = board::look(&checked(held_by_a_component), &id("in")).err();
    let nothing = board::look(&checked(laid_out), &id("feild")).err();

    assert_eq!(question.holds(), [&id("field"), &id("palette")]);
    assert!(
        matches!(&inside, Some(RenderError::InAComponent { component, .. }) if component == "ListRow #row"),
        "{inside:?}"
    );
    assert!(
        matches!(&nothing, Some(RenderError::NoSuchElement { nearest, .. }) if nearest == &["field"]),
        "{nothing:?}"
    );
}

/// A row that opens another screen, which has a chevron only in a compact layout, in a box narrower than a compact
/// window, two chips under a line of text and, farther down, a row that holds a chip.
fn framed() -> Board {
    board("T").of([section("S").of([
        stack()
            .width(300)
            .of([holder("opens", look::list_row("opens", RowSize::Regular).opens()).of([text("Settings")])]),
        text("Words").typeset(Type::Body),
        across().gap(Space::Small).of([
            frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs")),
            frame("folder", look::chip(ChipKind::Folder, ChipSize::Regular, "tests")),
        ]),
        stack().width(20).height(600).fill(Color::raised()),
        holder("holds", look::list_row("holds", RowSize::Regular))
            .of([frame("held", look::chip(ChipKind::Folder, ChipSize::Regular, "src"))]),
    ])])
}

#[test]
fn each_component_a_board_frames_is_cut_from_the_board_as_its_drawn_whole() {
    let board = checked(framed);
    let whole = board::render(&board, None).unwrap().image;
    let outline = board::outlined(&board, None).unwrap();

    let framed = board::frames(&board).unwrap();

    let [_, top, _, _] = at(&outline, "Chip #folder");
    assert_eq!(top.fract(), 0.5, "the words put the chips on a half point");
    let ids: Vec<&str> = framed.iter().map(|framed| framed.id.as_str()).collect();
    assert_eq!(ids, ["opens", "chip", "folder", "holds"], "the outermost of each, in the order they're written");
    for (framed, element) in framed.iter().zip(["ListRow #opens", "Chip #chip", "Chip #folder", "ListRow #holds"]) {
        let (left, top, right, bottom) = pixels(&outline, element);
        let cut = imageops::crop_imm(&whole, left, top, right - left, bottom - top).to_image();
        assert!(framed.image == cut, "{element} isn't as the whole board draws it");
    }
}

/// A chip drawn for what the board is, at each reach in a compact layout, and as a phone draws it.
fn drawn_for_each() -> Board {
    board("T").of([section("S").of([
        frame("alone", look::chip(ChipKind::File, ChipSize::Regular, "model.rs")),
        each(Reach::ALL).down([Width::Compact]).draws(at_a_width),
        each([Combination::PHONE]).draws(as_drawn),
    ])])
}

fn at_a_width(_: Reach, _: Width) -> Part {
    frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs"))
}

fn as_drawn(_: Combination) -> Part {
    frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs"))
}

#[test]
fn each_component_a_board_frames_says_its_reach_input_and_width() {
    let framed = board::frames(&checked(drawn_for_each)).unwrap();

    let named: Vec<String> =
        framed.iter().map(|framed| format!("{}/{}", framed.drawn_at.called(), framed.id)).collect();

    let as_the_board = "desk.pointer.wide/alone";
    let at_each_reach = ["desk.pointer.compact/desk.compact.chip", "handheld.pointer.compact/handheld.compact.chip"];
    assert_eq!(named, [as_the_board, at_each_reach[0], at_each_reach[1], "handheld.touch.wide/phone.chip"]);
}

/// A chip alone, and under a line of words, which puts it on a half point.
fn alone() -> Board {
    board("T").of([section("S").of([frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs"))])])
}

fn under_words() -> Board {
    board("T").of([section("S").of([
        text("Words").typeset(Type::Body),
        frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "model.rs")),
    ])])
}

#[test]
fn a_component_on_a_half_point_is_cut_as_it_is_on_a_whole_one() {
    let (alone, under_words) = (checked(alone), checked(under_words));
    let [_, top, _, _] = at(&board::outlined(&under_words, None).unwrap(), "Chip #chip");
    assert_eq!(top.fract(), 0.5, "the words put the chip on a half point");

    let (still, moved) = (board::frames(&alone).unwrap(), board::frames(&under_words).unwrap());

    assert!(still[0].image == moved[0].image, "a half point's move changed its picture");
}

fn taller_than_is_read_whole() -> Board {
    board("T").of([
        section("Now").id("now").of([stack().width(600).height(1400).fill(Color::raised())]),
        question("Q1", "Which").of([
            option("a", "One").of([text("A"), cost("Little.")]),
            option("b", "Two").of([text("B"), cost("More.")]),
            recommend("a", "Because."),
        ]),
    ])
}

#[test]
fn the_overview_is_the_whole_board_shrunk_with_each_section_and_question_marked() {
    let board = checked(taller_than_is_read_whole);
    let whole = board::render(&board, None).unwrap().image;
    let outline = board::outlined(&board, None).unwrap();

    let overview = board::overview(&board).unwrap();

    let (width, height) = overview.image.dimensions();
    assert_eq!(height, u32::from(READ_WHOLE), "{width} by {height} of {} by {}", whole.width(), whole.height());
    let plain = DynamicImage::ImageRgba8(whole).thumbnail_exact(width, height).into_rgba8();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "pixels")]
    let shrunk = |pixels: u32| (pixels as f32 * overview.scale) as u32;
    let marked = ["section #now", "question #Q1"].map(|element| pixels(&outline, element));
    let in_a_mark = |x: u32, y: u32| {
        marked.iter().any(|&(left, top, right, bottom)| {
            x + 2 >= shrunk(left) && x <= shrunk(right) + 2 && y + 2 >= shrunk(top) && y <= shrunk(bottom) + 2
        })
    };
    let mut drawn_over = Vec::new();
    let row_bytes = width as usize * 4;
    for y in 0..height {
        let start = y as usize * row_bytes;
        let a_row = &plain.as_raw()[start..start + row_bytes];
        let b_row = &overview.image.as_raw()[start..start + row_bytes];
        if a_row == b_row {
            continue;
        }
        for (x, (a, b)) in a_row.as_chunks::<4>().0.iter().zip(b_row.as_chunks::<4>().0).enumerate() {
            if a != b {
                drawn_over.push((u32::try_from(x).unwrap(), y));
            }
        }
    }
    assert!(!drawn_over.is_empty(), "nothing is marked");
    assert!(drawn_over.iter().all(|&(x, y)| in_a_mark(x, y)), "a mark is drawn outside a section or a question");
    for (left, top, _, _) in marked {
        assert!(drawn_over.contains(&(shrunk(left) + 4, shrunk(top) + 4)), "each has its name at its top left");
    }
}

fn swatches() -> Board {
    board("T").of([section("S").of([
        stack().id("a").width(100).height(40).fill(Color::done()),
        stack().id("b").width(60).height(40).fill(Color::stopped()),
        stack().id("wide").width(1500).height(40).fill(Color::done()),
        stack().id("as-wide").width(1500).height(40).fill(Color::stopped()),
    ])])
}

fn swatches_with_one_recoloured() -> Board {
    board("T").of([section("S").of([
        stack().id("a").width(100).height(40).fill(Color::done()),
        stack().id("b").width(60).height(40).fill(Color::warning()),
        stack().id("wide").width(1500).height(40).fill(Color::done()),
        stack().id("as-wide").width(1500).height(40).fill(Color::stopped()),
    ])])
}

fn count(image: &RgbaImage, colour: Rgba<u8>) -> usize {
    image.as_raw().as_chunks::<4>().0.iter().filter(|pixel| **pixel == colour.0).count()
}

#[test]
fn compare_sets_the_parts_named_on_one_picture_at_one_scale() {
    let board = checked(swatches);
    let colour = |of: &str| *board::render(&board, Some(&id(of))).unwrap().image.get_pixel(0, 0);
    let (done, stopped) = (colour("a"), colour("b"));

    let small = board::compare(&board, &[id("a"), id("b")]).unwrap();
    let wide = board::compare(&board, &[id("wide"), id("as-wide")]).unwrap();

    // Each at its true size, two pixels to a point: 100 by 40 points and 60 by 40.
    assert_eq!((small.scale, count(&small.image, done), count(&small.image, stopped)), (1.0, 200 * 80, 120 * 80));
    assert!(small.image.width() > 200 + 120, "side by side: {} wide", small.image.width());
    // 3,000 pixels wide each, so shrunk alike until the picture is one an agent reads whole.
    assert!(wide.scale < 1.0 && wide.image.width().max(wide.image.height()) <= u32::from(READ_WHOLE), "{}", wide.scale);
    assert!(wide.image.width() > u32::from(READ_WHOLE) - 8, "as big as is read whole: {} wide", wide.image.width());
    assert!(wide.scale > 0.5, "one under the other, which draws them twice as big as side by side: {}", wide.scale);
}

#[test]
fn a_drawing_says_which_elements_changed_since_the_picture_it_is_written_over() {
    let before = board::render(&checked(swatches), None).unwrap().image;
    let after = board::render(&checked(swatches_with_one_recoloured), None).unwrap();

    let same = board::changed(&after.image, &after);
    let changed = board::changed(&before, &after).unwrap();

    assert_eq!(same, None);
    assert_eq!((changed.ids, changed.elsewhere, changed.was), (vec![id("b")], false, None));
    // The swatch, 60 by 40 points, and 32 pixels round it, but for the board's edge on its left.
    assert_eq!(changed.region.map(|region| region.dimensions()), Some((120 + 64, 80 + 64)));
}
