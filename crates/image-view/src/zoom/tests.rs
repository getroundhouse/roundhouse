use gpui_kit::{Pixels, Point, point, px, size};
use proptest::prelude::{ProptestConfig as Config, prop_assert, proptest};
use proptest::test_runner::RngSeed;

use super::laid::{Laid, Ratio, Step, Zoom};

/// A room 600 by 400 points, on a screen with two pixels to a point.
fn laid((width, height): (u32, u32)) -> Laid {
    Laid { image: crate::PixelSize::new(width, height), room: size(px(600.0), px(400.0)), scale_factor: 2.0 }
}

/// The margin kept around an image: the room around a fitted one, and its edge.
fn margin() -> Pixels {
    look::Space::XLarge.size() + look::EDGE
}

fn ratios(laid: &Laid, from: Zoom, step: Step) -> Vec<String> {
    let mut zoom = from;
    let mut said = vec![laid.ratio(zoom).said()];
    loop {
        let next = laid.stepped(zoom, step);
        if next == zoom {
            return said;
        }
        zoom = next;
        said.push(laid.ratio(zoom).said());
    }
}

/// Where in the image, in its pixels, what's `at` in the room is.
fn under(laid: &Laid, zoom: Zoom, at: Point<Pixels>) -> (f32, f32) {
    let (origin, scale) = (laid.origin(zoom), laid.scale(zoom));
    (f32::from(at.x - origin.x) / scale, f32::from(at.y - origin.y) / scale)
}

#[test]
fn an_image_bigger_than_the_room_opens_whole_in_its_middle() {
    let laid = laid((4000, 1000));
    let across = px(600.0) - margin() * 2.0;

    let (scale, origin) = (laid.scale(Zoom::Fit), laid.origin(Zoom::Fit));

    assert!((px(4000.0 * scale) - across).abs() < px(0.01), "as wide as the room less its margins");
    assert_eq!(origin.x, margin());
    assert_eq!(origin.y, (px(400.0) - px(1000.0 * scale)) / 2.0, "and in the middle down");
}

#[test]
fn an_image_smaller_than_the_room_opens_at_a_point_to_each_pixel() {
    let laid = laid((200, 100));

    assert_eq!(laid.ratio(Zoom::Fit), Ratio(2.0), "two of this screen's pixels to each of the image's");
    assert_eq!(laid.origin(Zoom::Fit), point(px(200.0), px(150.0)));
}

#[test]
fn the_keys_step_through_each_doubling_of_the_images_own_pixels_from_fitted() {
    let laid = laid((6000, 26_000));

    let zoomed_in = ratios(&laid, Zoom::Fit, Step::In);

    assert_eq!(zoomed_in, ["2.7%", "3.1%", "6.2%", "12.5%", "25%", "50%", "100%", "200%", "400%", "800%"]);
    let at_most = laid.about(Zoom::Fit, point(px(0.0), px(0.0)), Ratio(8.0));
    let mut back = zoomed_in;
    back.reverse();
    assert_eq!(ratios(&laid, at_most, Step::Out), back, "and back the same way, to fitted");
    assert_eq!(laid.stepped(laid.stepped(Zoom::Fit, Step::In), Step::Out), Zoom::Fit, "which follows the room again");
}

/// Fitted, it's at 200% on this screen, so its own pixels are a step out.
#[test]
fn a_small_image_steps_out_to_its_own_pixels_and_no_further() {
    let laid = laid((200, 100));

    assert_eq!(ratios(&laid, Zoom::Fit, Step::Out), ["200%", "100%"]);
    assert_eq!(ratios(&laid, Zoom::Fit, Step::In), ["200%", "400%", "800%"]);
    assert_eq!(laid.stepped(laid.actual(Zoom::Fit), Step::In), Zoom::Fit, "and back in to fitted");
}

#[test]
fn actual_size_is_a_pixel_of_the_image_to_one_of_the_screen_about_the_middle_of_what_shows() {
    let laid = laid((6000, 26_000));

    let actual = laid.actual(Zoom::Fit);

    assert_eq!(laid.ratio(actual), Ratio::ACTUAL);
    assert!((laid.scale(actual) - 0.5).abs() < 1e-6, "half a point to a pixel, at two pixels to a point");
    let middle = under(&laid, actual, point(px(300.0), px(200.0)));
    assert!((middle.0 - 3000.0).abs() < 1.0 && (middle.1 - 13_000.0).abs() < 1.0, "the image's middle, at {middle:?}");
}

#[test]
fn a_zoom_is_said_in_whole_percents_and_in_tenths_where_its_small() {
    let said = [0.027, 0.0625, 0.125, 0.2, 0.5, 1.0, 1.526, 8.0].map(|ratio| Ratio(ratio).said());

    assert_eq!(said, ["2.7%", "6.2%", "12.5%", "20%", "50%", "100%", "153%", "800%"]);
}

#[test]
fn a_fitted_image_has_nowhere_to_move_to() {
    let laid = laid((6000, 26_000));

    assert_eq!(laid.moved(Zoom::Fit, point(px(40.0), px(-90.0))), Zoom::Fit);
}

#[test]
fn an_image_moves_with_the_pointer_until_its_edge_is_a_margin_inside_the_rooms() {
    let laid = laid((6000, 26_000));
    let actual = laid.actual(Zoom::Fit);
    let was = laid.origin(actual);

    let moved = laid.moved(actual, point(px(-40.0), px(90.0)));

    assert_eq!(laid.origin(moved), was + point(px(-40.0), px(90.0)));
    let far = laid.moved(actual, point(px(1e6), px(1e6)));
    assert_eq!(laid.origin(far), point(margin(), margin()), "its top left corner, with the margin showing");
    let back = laid.moved(far, point(px(-10.0), px(-10.0)));
    assert_eq!(laid.origin(back), point(margin() - px(10.0), margin() - px(10.0)), "and back from there at once");
    let end = laid.origin(laid.moved(actual, point(px(-1e6), px(-1e6))));
    assert_eq!(end, point(px(600.0) - margin() - px(3000.0), px(400.0) - margin() - px(13_000.0)), "its other corner");
}

/// Wider than the room and less tall, it moves only across.
#[test]
fn an_image_stays_in_the_middle_along_a_side_it_has_room_to_spare_on() {
    let laid = laid((4000, 300));
    let actual = laid.actual(Zoom::Fit);

    let moved = laid.moved(actual, point(px(-50.0), px(-50.0)));

    assert_eq!(laid.origin(moved), point(laid.origin(actual).x - px(50.0), px(125.0)));
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    /// Zooming with the wheel or a pinch is about the pointer, so what's looked at stays under it. An edge of the
    /// image that would come further inside the room than its margin stops that, so only where none does.
    #[test]
    fn what_is_under_the_pointer_stays_under_it_as_the_image_zooms(
        from in 0.3_f32..4.,
        to in 0.3_f32..4.,
        at in (0_f32..600., 0_f32..400.),
        by in (-2000_f32..2000., -9000_f32..9000.),
    ) {
        let laid = laid((6000, 26_000));
        let at = point(px(at.0), px(at.1));
        let before = laid.moved(laid.about(Zoom::Fit, at, Ratio(from)), point(px(by.0), px(by.1)));
        let was_under = under(&laid, before, at);

        let after = laid.about(before, at, Ratio(to));

        let (origin, scale) = (laid.origin(after), laid.scale(after));
        let stopped = |origin: Pixels, room: f32, side: f32| {
            origin >= margin() - px(1.) || origin <= px(room - side * scale) - margin() + px(1.)
        };
        let now_under = under(&laid, after, at);
        if !stopped(origin.x, 600., 6000.) {
            prop_assert!((now_under.0 - was_under.0).abs() < 2., "across, {} became {}", was_under.0, now_under.0);
        }
        if !stopped(origin.y, 400., 26_000.) {
            prop_assert!((now_under.1 - was_under.1).abs() < 2., "down, {} became {}", was_under.1, now_under.1);
        }
    }

    /// However it's zoomed and moved, an image shows no more than its margin past an edge along a side it's longer
    /// than the room on, and is in the middle along one it isn't.
    #[test]
    fn an_image_never_leaves_more_than_its_margin_bare(
        ratio in 0.05_f32..8.,
        at in (0_f32..600., 0_f32..400.),
        by in (-90_000_f32..90_000., -90_000_f32..90_000.),
    ) {
        let laid = laid((6000, 26_000));
        let zoom = laid.moved(laid.about(Zoom::Fit, point(px(at.0), px(at.1)), Ratio(ratio)), point(px(by.0), px(by.1)));

        let (origin, scale) = (laid.origin(zoom), laid.scale(zoom));

        for (start, drawn, room) in [(origin.x, px(6000. * scale), px(600.)), (origin.y, px(26_000. * scale), px(400.))] {
            let (end, nearly) = (start + drawn, px(0.01));
            if drawn + margin() * 2. > room + px(0.5) {
                let kept = start <= margin() + nearly && end >= room - margin() - nearly;
                prop_assert!(kept, "{start:?} to {end:?} of {room:?}");
            } else {
                prop_assert!((start - (room - end)).abs() < nearly, "{start:?} to {end:?} of {room:?}");
            }
        }
    }
}
