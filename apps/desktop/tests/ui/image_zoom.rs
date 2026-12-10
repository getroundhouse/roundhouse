//! An image in the file tab zooms and moves in the window, whatever hub it came from, so these open on a fake hub
//! holding a made-up image.

#![cfg(test)]

use std::io::Cursor;
use std::sync::LazyLock;

use desktop::file_view::FileView;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, px,
};
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::model::{FileContents, WorktreeFiles};

use crate::images::in_a_workspace;
use crate::support::{FakeHub, Ui};

/// Bigger than the tab both ways, so it opens smaller than it is and has somewhere to go at its own pixels.
const BOARD: (u32, u32) = (3000, 4000);

/// Shared across threads in `cargo test` and across processes in `nextest`, so the 12 MP test board encodes once.
static BOARD_PNG: LazyLock<Vec<u8>> = LazyLock::new(|| {
    process::testing::kept("image-zoom-board.png", |path| std::fs::write(path, encode_png(BOARD.0, BOARD.1)))
        .and_then(|path| std::fs::read(path).ok())
        .unwrap_or_else(|| encode_png(BOARD.0, BOARD.1))
});

fn encode_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    let pixels = [200, 30, 30, 255].repeat(width as usize * height as usize);
    image::RgbaImage::from_raw(width, height, pixels).unwrap().write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

fn png(width: u32, height: u32) -> FileContents {
    let bytes = if (width, height) == BOARD { BOARD_PNG.clone() } else { encode_png(width, height) };
    FileContents::Image { media_type: MediaType::Png, data: AttachmentBytes::new(bytes), version: None }
}

/// Opens `board.png`, of this size, beside `shot.png`, which is 30 by 20.
fn opening_an_image(cx: &mut TestAppContext, (width, height): (u32, u32)) -> (FakeHub, Ui<'_>, Entity<FileView>) {
    let (hub, mut ui) = in_a_workspace(cx, |world, _| {
        let paths = vec!["board.png".to_string(), "shot.png".to_string()];
        world.worktree = WorktreeFiles { paths, folders: Vec::new(), truncated: false };
        world.worktree_files.insert("board.png".to_string(), png(width, height));
        world.worktree_files.insert("shot.png".to_string(), png(30, 20));
    });
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list it", |ui| ui.has("all-file-board.png"));
    let viewer = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap();
    ui.click("all-file-board.png");
    ui.wait("the image to be drawn", |ui| said(ui, &viewer).is_some());
    (hub, ui, viewer)
}

fn said(ui: &Ui<'_>, viewer: &Entity<FileView>) -> Option<String> {
    ui.cx.read_entity(viewer, FileView::zoom_said)
}

/// The image inside its edge, in the window.
fn image(ui: &mut Ui<'_>) -> Bounds<Pixels> {
    let edged = ui.bounds(image_view::IMAGE_ID);
    Bounds::from_corners(
        edged.origin + point(look::EDGE, look::EDGE),
        edged.bottom_right() - point(look::EDGE, look::EDGE),
    )
}

/// The screen's pixels across the image as it's drawn.
fn pixels_across(ui: &mut Ui<'_>) -> f32 {
    let scale = ui.cx.update_window(ui.handle, |_, window, _| window.scale_factor()).unwrap();
    f32::from(image(ui).size.width) * scale
}

/// Where in the image, as a share of its width and height, what's at `at` in the window is.
fn under(ui: &mut Ui<'_>, at: Point<Pixels>) -> (f32, f32) {
    let image = image(ui);
    ((at.x - image.origin.x) / image.size.width, (at.y - image.origin.y) / image.size.height)
}

#[gpui_kit::test]
fn an_image_opens_fitted_and_goes_to_its_own_pixels_and_back_by_a_key_or_the_bar(cx: &mut TestAppContext) {
    let (_hub, mut ui, viewer) = opening_an_image(cx, BOARD);
    let (tab, fitted) = (ui.bounds(image_view::VIEW_ID), image(&mut ui));
    let fitted_said = said(&ui, &viewer).unwrap();
    assert!(tab.contains(&fitted.origin) && tab.contains(&fitted.bottom_right()), "{fitted:?} is whole in {tab:?}");
    assert_ne!(fitted_said, "100%");

    ui.press("secondary-0");

    assert_eq!(said(&ui, &viewer).as_deref(), Some("100%"));
    assert!((pixels_across(&mut ui) - 3000.0).abs() < 0.5, "each of its pixels on one of the screen's");
    assert!(image(&mut ui).contains(&tab.center()), "about the middle, so the tab is still full of it");
    ui.press("secondary-9");
    assert_eq!((said(&ui, &viewer), image(&mut ui)), (Some(fitted_said.clone()), fitted), "fitted again");
    ui.click("image-actual-size");
    assert_eq!(said(&ui, &viewer).as_deref(), Some("100%"), "and from the bar");
    ui.click("image-fit");
    assert_eq!((said(&ui, &viewer), image(&mut ui)), (Some(fitted_said), fitted));
}

#[gpui_kit::test]
fn the_keys_zoom_an_image_a_doubling_at_a_time(cx: &mut TestAppContext) {
    let (_hub, mut ui, viewer) = opening_an_image(cx, BOARD);
    let fitted = said(&ui, &viewer);
    ui.press("secondary-0");

    ui.press("secondary-=");

    assert_eq!(said(&ui, &viewer).as_deref(), Some("200%"));
    ui.press("secondary--");
    ui.press("secondary--");
    assert_eq!(said(&ui, &viewer).as_deref(), Some("50%"));
    for _ in 0..12 {
        ui.press("secondary--");
    }
    assert_eq!(said(&ui, &viewer), fitted, "and no smaller than fitted");
}

#[gpui_kit::test]
fn a_zoomed_image_moves_with_the_wheel_and_with_the_pointer_held_on_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = opening_an_image(cx, BOARD);
    ui.press("secondary-0");
    let was = image(&mut ui).origin;

    ui.scroll(image_view::VIEW_ID, ScrollDelta::Pixels(point(px(-30.0), px(-80.0))));

    assert_eq!(image(&mut ui).origin, was + point(px(-30.0), px(-80.0)), "with the wheel");
    let from = ui.bounds(image_view::VIEW_ID).center();
    let to = from + point(px(40.0), px(25.0));
    ui.send(MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() });
    ui.send(MouseMoveEvent { position: to, pressed_button: Some(MouseButton::Left), ..Default::default() });
    assert_eq!(image(&mut ui).origin, was + point(px(10.0), px(-55.0)), "and with the pointer, as it's held");
    ui.send(MouseUpEvent { button: MouseButton::Left, position: to, click_count: 1, ..Default::default() });
    ui.send(MouseMoveEvent { position: from, ..Default::default() });
    assert_eq!(image(&mut ui).origin, was + point(px(10.0), px(-55.0)), "and not once it's let go");
}

#[gpui_kit::test]
fn the_wheel_with_cmd_held_and_a_pinch_zoom_an_image_about_the_pointer(cx: &mut TestAppContext) {
    let (_hub, mut ui, viewer) = opening_an_image(cx, BOARD);
    ui.press("secondary-0");
    let tab = ui.bounds(image_view::VIEW_ID);
    let at = tab.origin + point(tab.size.width / 4.0, tab.size.height / 3.0);
    let (was_across, was_under) = (pixels_across(&mut ui), under(&mut ui, at));
    let same_place = |ui: &mut Ui<'_>| {
        let now = under(ui, at);
        (now.0 - was_under.0).abs() < 1e-3 && (now.1 - was_under.1).abs() < 1e-3
    };

    let (up, held) = (ScrollDelta::Pixels(point(px(0.0), px(60.0))), ui.cx.update(|cx| Modifiers::secondary_key(cx)));
    ui.send(ScrollEvent { position: at, delta: up, modifiers: held, ..Default::default() });

    let zoomed_across = pixels_across(&mut ui);
    assert!(zoomed_across > was_across * 1.2, "bigger, at {zoomed_across} from {was_across}");
    assert!(same_place(&mut ui), "with what was under the pointer still under it");
    ui.send(PinchEvent { position: at, delta: -0.5, phase: TouchPhase::Moved, ..Default::default() });
    let pinched = pixels_across(&mut ui);
    assert!(
        (pinched - zoomed_across / 2.0).abs() < 1.0,
        "half as big for a pinch of a half, at {pinched} from {zoomed_across}"
    );
    assert!(same_place(&mut ui));
    ui.send(PinchEvent { position: at, delta: -0.99, phase: TouchPhase::Moved, ..Default::default() });
    ui.press("secondary--");
    assert!(said(&ui, &viewer).is_some_and(|said| said != "100%"));
    assert!(tab.contains(&image(&mut ui).origin), "and pinched as small as it goes, it's fitted");
}

/// Smaller than the tab, it opens at a point to each pixel, which is as big as it was shown before it could zoom.
#[gpui_kit::test]
fn a_small_image_opens_at_a_point_to_each_pixel_and_has_nowhere_to_move(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = opening_an_image(cx, (30, 20));
    let was = image(&mut ui);
    assert_eq!(was.size, gpui_kit::size(px(30.0), px(20.0)));

    ui.scroll(image_view::VIEW_ID, ScrollDelta::Pixels(point(px(-30.0), px(-80.0))));

    assert_eq!(image(&mut ui), was);
}

/// A file read again, as at the end of a turn, shows what changed where it was being looked at.
#[gpui_kit::test]
fn an_image_keeps_its_zoom_and_place_as_its_read_again_and_another_file_starts_fitted(cx: &mut TestAppContext) {
    let (_hub, mut ui, viewer) = opening_an_image(cx, BOARD);
    ui.press("secondary-0");
    ui.scroll(image_view::VIEW_ID, ScrollDelta::Pixels(point(px(-30.0), px(-80.0))));
    let was = image(&mut ui);

    ui.cx.update(|cx| viewer.update(cx, FileView::refresh));
    ui.wait_for_every_call();

    assert_eq!(image(&mut ui), was);
    ui.click("all-file-shot.png");
    ui.wait("the other image", |ui| image(ui).size.width == px(30.0));
    ui.click("all-file-board.png");
    ui.wait("the first again", |ui| image(ui).size.width != px(30.0));
    assert!(ui.bounds(image_view::VIEW_ID).contains(&image(&mut ui).bottom_right()), "whole again");
}
