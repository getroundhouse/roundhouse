//! How a part is now, shown as the gallery's picture of it: drawn pixel for pixel, cut to the box a board gives, and
//! refused as it's drawn where its image isn't fetched or its cut runs past it. The gallery here is a folder a test
//! makes, since a checkout needn't have fetched the real one's images.

use std::path::Path;

use board::outline::Checked;
use board::prelude::*;
use board::{Id, Problem, RenderError, Screens};
use image::{Rgba, RgbaImage, imageops};
use tempfile::TempDir;

/// 48 by 32 pixels, no two alike, so a picture of it that's moved, scaled or smoothed isn't it.
fn sample() -> RgbaImage {
    RgbaImage::from_fn(48, 32, |x, y| {
        let step = |value: u32| u8::try_from(value).unwrap();
        Rgba([step(x * 5), step(y * 7), step((x + y) % 2 * 255), 255])
    })
}

/// A gallery of one screen, `sample`, whose image is `sample()`, and one, `unfetched`, that's Git LFS's pointer.
fn gallery() -> (TempDir, Screens) {
    let folder = tempfile::tempdir().unwrap();
    sample().save(folder.path().join("sample.png")).unwrap();
    let pointer = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 9\n", "0".repeat(64));
    std::fs::write(folder.path().join("unfetched.png"), pointer).unwrap();
    let screens = Screens::in_folder(folder.path());
    (folder, screens)
}

fn drawn_alone(board: &Checked, id: &str) -> RgbaImage {
    board::render(board, Some(&Id::new(id).unwrap())).unwrap().image
}

fn now() -> Board {
    board("T").of([
        section("Now").of([screen("sample").id("whole"), screen("sample").id("part").cut(4, 2, 10, 6)]),
        note("part", "On it."),
    ])
}

#[test]
fn a_screen_is_the_gallerys_image_pixel_for_pixel_and_a_cut_is_that_box_of_it() {
    let (_folder, screens) = gallery();
    let board = Checked::new(now, &screens).unwrap();

    let (whole, part) = (drawn_alone(&board, "whole"), drawn_alone(&board, "part"));

    // Two pixels to a point, so the box 10 by 6 points at 4, 2 is 20 by 12 pixels at 8, 4.
    assert!(imageops::crop_imm(&whole, 0, 0, 48, 32).to_image() == sample(), "the whole screen isn't its image");
    assert_eq!((whole.width(), part.width()), (48, 20), "each is as wide as what it shows");
    assert!(
        imageops::crop_imm(&part, 0, 0, 20, 12).to_image() == imageops::crop_imm(&sample(), 8, 4, 20, 12).to_image(),
        "the cut isn't that box of its image"
    );
    assert!(part.height() > 12 && whole.height() > 32, "a caption is under each");
}

#[test]
fn a_note_pinned_to_a_screen_lands_on_it() {
    let (_folder, screens) = gallery();
    let board = Checked::new(now, &screens).unwrap();

    let said = board::inspect(&board, None).unwrap();

    let line = said.lines().find(|line| line.contains("screen #part \"sample\"")).unwrap();
    assert!(line.contains(", 10 × "), "as wide as its cut: {said}");
    assert!(said.ends_with("no warnings\n"), "{said}");
}

fn unfetched() -> Board {
    board("T").of([section("Now").of([screen("unfetched")])])
}

fn cut_past_it() -> Board {
    board("T").of([section("Now").of([screen("sample").cut(0, 0, 24, 16), screen("sample").cut(20, 0, 5, 16)])])
}

#[test]
fn a_screen_whose_image_isnt_fetched_passes_the_check_and_says_so_as_its_drawn() {
    let (folder, screens) = gallery();
    let board = Checked::new(unfetched, &screens).unwrap();

    let refused = board::render(&board, None).err();

    let Some(RenderError::NotFetched { file }) = &refused else { panic!("{refused:?}") };
    assert_eq!(file.as_path(), folder.path().join("unfetched.png").as_path() as &Path);
}

#[test]
fn a_cut_that_runs_past_its_screen_is_refused_as_its_drawn() {
    let (_folder, screens) = gallery();
    let board = Checked::new(cut_past_it, &screens).unwrap();

    let refused = board::render(&board, None).err();

    let Some(RenderError::Refused(refusals)) = &refused else { panic!("{refused:?}") };
    let problems: Vec<&Problem> = refusals.iter().map(|refusal| &refusal.problem).collect();
    assert_eq!(problems, [&Problem::CutPastScreen { name: "sample".into(), size: "24 by 16".into() }]);
}
