//! A screen in its whole window, and a screen from a build with a change: the gallery's drawings of them, which no
//! checkout has until the gallery is asked. A window has an edge round it, a ring is drawn round a place in what a
//! screen shows, and a picture the gallery hasn't drawn is said with what draws it. The gallery here is two folders a
//! test makes.

use board::outline::Checked;
use board::prelude::*;
use board::{Id, Problem, RenderError, Screens};
use image::{Rgba, RgbaImage, imageops};
use tempfile::TempDir;

/// 96 by 64 pixels, no two alike, so a picture of it that's moved, scaled or smoothed isn't it.
fn sample() -> RgbaImage {
    RgbaImage::from_fn(96, 64, |x, y| {
        let step = |value: u32| u8::try_from(value).unwrap();
        Rgba([step(x * 2), step(y * 3), step((x + y) % 2 * 255), 255])
    })
}

/// A gallery whose one approved screen is `sample`, with the folder it draws into when it's asked, where `drawn`
/// names the files that are `sample()`.
fn gallery(drawn: &[&str]) -> (TempDir, TempDir, Screens) {
    let (approved, asked) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    sample().save(approved.path().join("sample.png")).unwrap();
    for file in drawn {
        let file = asked.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        sample().save(file).unwrap();
    }
    let screens = Screens::in_folder(approved.path()).drawn_in(asked.path());
    (approved, asked, screens)
}

fn in_its_window() -> Board {
    board("T").of([section("Now").of([
        screen("sample").id("window").window().ring(16, 10, 12, 8),
        screen("sample").id("red").built("red").window(),
    ])])
}

#[test]
fn a_window_is_the_gallerys_drawing_with_an_edge_round_it_and_a_ring_round_the_place_named() {
    let (_approved, _asked, screens) = gallery(&["windows/sample.png", "built/red/windows/sample.png"]);
    let board = Checked::new(in_its_window, &screens).unwrap();

    let window = board::render(&board, Some(&Id::new("window").unwrap())).unwrap().image;
    let said = board::outlined(&board, None).unwrap();

    // Two pixels to a point: an edge 2 points wide is 4 pixels, so the picture starts 4 pixels in.
    assert_eq!(window.width(), 96 + 8, "as wide as the picture and its edge");
    let picture = imageops::crop_imm(&window, 4, 4, 96, 64).to_image();
    assert_ne!(window.get_pixel(1, 1), sample().get_pixel(0, 0), "an edge is round it");
    assert_eq!(picture.get_pixel(0, 0), sample().get_pixel(0, 0), "the picture is the gallery's");
    // The box 12 by 8 points at 16, 10 is pixels 32..56 by 20..36, and its ring is outside it.
    assert_eq!(picture.get_pixel(44, 28), sample().get_pixel(44, 28), "what's ringed isn't drawn over");
    assert_ne!(picture.get_pixel(44, 14), sample().get_pixel(44, 14), "a ring is over the picture above the box");
    assert_ne!(picture.get_pixel(26, 28), sample().get_pixel(26, 28), "and beside it");
    assert!(said.contains("screen in its window #window \"sample\""), "{said}");
    assert!(said.contains("screen in its window built as red #red \"sample\""), "{said}");
}

fn not_drawn() -> Board {
    board("T").of([section("Now").of([
        screen("sample").window(),
        screen("sample").built("red"),
        // A build may add a screen, so one from a build needn't be among the approved.
        screen("added").built("red").window(),
    ])])
}

#[test]
fn a_picture_the_gallery_hasnt_drawn_passes_the_check_and_says_what_draws_it() {
    let (_approved, _asked, screens) = gallery(&[]);
    let board = Checked::new(not_drawn, &screens).unwrap();

    let refused = board::render(&board, None).err();

    let Some(RenderError::NotDrawn { commands }) = &refused else { panic!("{refused:?}") };
    let run = "cargo test -p desktop --test ui gallery::windows -- --ignored";
    assert_eq!(
        commands,
        &[
            format!("ROUNDHOUSE_WINDOWS=sample {run}"),
            format!("ROUNDHOUSE_BUILT=red ROUNDHOUSE_WINDOWS=added,sample {run}")
        ]
    );
}

fn beside_a_window_not_drawn() -> Board {
    board("T").of([section("Now").of([screen("sample").id("approved"), screen("sample").id("window").window()])])
}

#[test]
fn a_part_drawn_alone_or_a_board_with_only_its_approved_screens_needs_no_other_picture() {
    let (_approved, _asked, screens) = gallery(&[]);
    let board = Checked::new(beside_a_window_not_drawn, &screens).unwrap();

    let alone = board::render(&board, Some(&Id::new("approved").unwrap())).map(|drawn| drawn.image.width());
    let whole = board::render(&board, None).err();
    let approved_only = board.clone().with_approved_screens_only();
    let without = board::outlined(&approved_only, None);

    assert!(matches!(alone, Ok(96)), "the approved picture, with the window beside it not drawn: {alone:?}");
    assert!(matches!(whole, Some(RenderError::NotDrawn { .. })), "{whole:?}");
    let without = without.unwrap();
    assert!(without.contains("screen #approved"), "the approved screen is kept:\n{without}");
    assert!(without.contains("stack #window"), "the window is an empty box, keeping its ID:\n{without}");
}

fn ringed_past_it() -> Board {
    board("T")
        .of([section("Now")
            .of([screen("sample").ring(40, 24, 8, 8), screen("sample").cut(0, 0, 10, 10).ring(8, 0, 5, 5)])])
}

#[test]
fn a_ring_that_runs_past_what_a_screen_shows_is_refused_as_its_drawn() {
    let (_approved, _asked, screens) = gallery(&[]);
    let board = Checked::new(ringed_past_it, &screens).unwrap();

    let refused = board::render(&board, None).err();

    let Some(RenderError::Refused(refusals)) = &refused else { panic!("{refused:?}") };
    let problems: Vec<&Problem> = refusals.iter().map(|refusal| &refusal.problem).collect();
    assert_eq!(problems, [&Problem::RingPastScreen { name: "sample".into(), size: "10 by 10".into() }]);
}
