//! Live app scenes are drawn pixel for pixel.

use board::outline::Checked;
use board::prelude::*;
use board::{Id, Problem, RenderError};
use image::{RgbaImage, imageops};

fn drawn_alone(board: &Checked, id: &str) -> RgbaImage {
    board::render(board, Some(&Id::new(id).unwrap())).unwrap().image
}

fn app_states() -> Board {
    board("T").of([section("Goals").of([
        scene("goal-steps").id("steps"),
        scene("goal-steps").window().id("window"),
        scene("phone/goal").id("phone").cut(10, 20, 280, 400),
    ])])
}

#[test]
fn a_scene_shows_the_apps_pixels_without_any_saved_pictures() {
    let board = Checked::new(app_states).unwrap();
    let text: std::sync::Arc<dyn gpui_kit::PlatformTextSystem> =
        std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let desktop = desktop_scenes::find("goal-steps").unwrap().draw(&text);
    let phone = mobile_scenes::screens().find(|scene| scene.name() == "goal").unwrap().draw(&text);

    let check = |id, edge, expected: RgbaImage| {
        let shown = drawn_alone(&board, id);
        assert_eq!(shown.width(), expected.width() + edge * 2, "{id}");
        let picture = imageops::crop_imm(&shown, edge, edge, expected.width(), expected.height()).to_image();
        assert!(picture == expected, "{id} differs from the app");
    };
    check("steps", 0, desktop.picture.image);
    let desktop_scenes::SceneWindow::CroppedFrom(window) = desktop.window else {
        panic!("expected a crop of the window")
    };
    check("window", 4, window);
    check("phone", 0, imageops::crop_imm(&phone.image, 20, 40, 560, 800).to_image());
    let outline = board::outlined(&board, None).unwrap();
    assert!(outline.contains("scene in its window #window"), "{outline}");

    let comparison = board::outlined(&board.without_windows(), None).unwrap();
    assert!(comparison.contains("scene #steps"), "{comparison}");
    assert!(comparison.contains("scene #phone"), "{comparison}");
    assert!(comparison.contains("stack #window"), "{comparison}");
}

#[test]
fn a_misspelling_suggests_an_app_scene_and_a_sheet_isnt_a_scene() {
    let refused = Checked::new(|| board("T").of([section("Now").of([scene("reqest-failed"), scene("mark-states")])]))
        .unwrap_err();
    assert!(
        matches!(&refused[0].problem, Problem::NoSuchScene { nearest, .. } if nearest.iter().any(|name| name == "request-failed"))
    );
    assert!(matches!(&refused[1].problem, Problem::NoSuchScene { name, .. } if name == "mark-states"));
}

#[test]
fn cuts_and_rings_are_checked_against_the_view_being_rendered() {
    let board = Checked::new(|| {
        board("T").of([section("Now").of([
            scene("goal-steps").id("ok").window().cut(0, 0, 60, 60).ring(10, 10, 20, 20),
            scene("phone/goal").cut(0, 0, 6000, 40),
            scene("goal-steps").cut(0, 0, 10, 10).ring(8, 0, 5, 5),
        ])])
    })
    .unwrap();
    let image = drawn_alone(&board, "ok");
    assert_eq!(image.width(), 120);
    let Some(RenderError::Refused(refusals)) = board::render(&board, None).err() else { panic!() };
    assert_eq!(refusals.len(), 2);
    assert!(matches!(refusals[0].problem, Problem::CutPastScene { .. }));
    assert!(matches!(&refusals[1].problem, Problem::RingPastScene { size, .. } if size == "10 by 10"));
}
