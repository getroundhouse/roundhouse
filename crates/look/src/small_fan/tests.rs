use gpui_kit::{Bounds, Pixels, point, px, size};
use proptest::prelude::{Just, Strategy, prop_assert, prop_assert_eq, prop_oneof, proptest};
use proptest::test_runner::{Config, RngSeed};

use super::approved::APPROVED;
use super::draws;
use super::layout::{Layout, Turntable};
use super::placed::SmallFan;
use crate::fan::ASPECT;
use crate::traits::Reach;
use crate::whole_pixels::in_pixels;

fn mark(width: f32, at: (f32, f32)) -> Bounds<Pixels> {
    Bounds::new(point(px(at.0), px(at.1)), size(px(width), px(width * ASPECT)))
}

#[test]
fn the_fan_is_laid_out_as_the_design_draws_it() {
    for approved in &APPROVED {
        let layout = Layout::of(approved.wide);

        assert_eq!(layout.dot, approved.dot, "{} wide: a dot", approved.wide);
        assert_eq!(layout.turntable, approved.turntable, "{} wide", approved.wide);
        assert_eq!(layout.rows, approved.rows, "{} wide", approved.wide);
    }
}

#[test]
fn the_fan_sits_in_its_box_as_the_design_draws_it() {
    for approved in &APPROVED {
        let fan = SmallFan::within(mark(approved.width, (0., 0.)), approved.scale);

        assert_eq!(fan.middle, approved.middle, "{} points at {}", approved.width, approved.scale);
        let (up, down) = fan.layout.reach();
        let (top, bottom) = (fan.middle.1 - up, fan.middle.1 + down);
        assert!(top >= 0. && bottom <= f32::from(approved.tall), "{} wide: from {top} to {bottom}", approved.wide);
    }
}

#[test]
fn only_a_mark_up_to_32_wide_at_a_desk_is_drawn_small() {
    for (width, reach, small) in [
        (16., Reach::Desk, true),
        (26., Reach::Desk, true),
        (32., Reach::Desk, true),
        (33., Reach::Desk, false),
        (72., Reach::Desk, false),
        (22., Reach::Handheld, false),
        (26., Reach::Handheld, false),
    ] {
        assert_eq!(draws(px(width), reach), small, "{width} wide at {reach:?}");
    }
}

/// A mark's width in points, to a tenth, the display's pixels to a point, and where the mark's corner is, which a
/// list scrolled part of a pixel puts between pixels.
fn marks() -> impl Strategy<Value = (f32, f32, (f32, f32))> {
    let scale = prop_oneof![Just(1.0_f32), Just(1.25), Just(1.5), Just(1.75), Just(2.0), Just(3.0)];
    (120_u16..=320, scale, (0_u16..4000, 0_u16..4000)).prop_map(|(tenths, scale, at)| {
        (f32::from(tenths) / 10., scale, (f32::from(at.0) / 10., f32::from(at.1) / 10.))
    })
}

proptest! {
    #![proptest_config(Config { cases: 2048, rng_seed: RngSeed::Fixed(7), failure_persistence: None, ..Config::default() })]

    #[test]
    fn every_dot_and_the_turntable_cover_whole_pixels_inside_the_mark((width, scale, at) in marks()) {
        let bounds = mark(width, at);
        let fan = SmallFan::within(bounds, scale);
        let (left, top) = (in_pixels(bounds.origin.x, scale), in_pixels(bounds.origin.y, scale));
        let (right, bottom) = (left + in_pixels(bounds.size.width, scale), top + in_pixels(bounds.size.height, scale));

        let whole = |pixels: f32| (pixels - pixels.round()).abs() < 1e-3;
        let radius = fan.dot() / px(1.) * scale;
        for dot in fan.dots() {
            let (x, y) = (dot.at.x / px(1.) * scale, dot.at.y / px(1.) * scale);
            prop_assert!(whole(x - radius) && whole(y - radius) && whole(2. * radius), "a dot at {x}, {y}, {radius} out");
            prop_assert!(x - radius >= left - 1e-3 && x + radius <= right + 1e-3, "a dot from {} to {}", x - radius, x + radius);
            prop_assert!(y - radius >= top - 1e-3, "a dot's top at {}", y - radius);
        }
        let turntable = fan.turntable();
        let (x, y) = (fan.center().x / px(1.) * scale, fan.center().y / px(1.) * scale);
        for radius in [turntable.radius / px(1.) * scale, turntable.hub / px(1.) * scale] {
            prop_assert!(whole(x - radius) && whole(y - radius) && whole(2. * radius), "the turntable, {radius} out");
            prop_assert!(y + radius <= bottom + 1e-3, "the turntable's bottom at {}", y + radius);
        }
        prop_assert!(turntable.line.is_none_or(|line| whole(line / px(1.) * scale)));
    }

    #[test]
    fn every_dot_is_clear_of_the_others_and_of_the_turntable((width, scale, _) in marks()) {
        let layout = Layout::of(crate::whole_pixels::whole(width * scale));
        let dot = f32::from(layout.dot);
        let dots: Vec<(f32, f32)> = layout.rows.iter().flatten().map(|(x, y)| (f32::from(*x), f32::from(*y))).collect();

        for (i, a) in dots.iter().enumerate() {
            for b in &dots[i + 1..] {
                let apart = (a.0 - b.0).hypot(a.1 - b.1);
                prop_assert!(apart >= dot + 1., "dots at {a:?} and {b:?}, each {dot} wide, are {apart} apart");
            }
            let from_turntable = a.0.hypot(a.1) - dot / 2. - f32::from(layout.turntable.across()) / 2.;
            prop_assert!(from_turntable >= 1., "the dot at {a:?} is {from_turntable} from the turntable");
        }
    }

    #[test]
    fn both_halves_of_the_fan_are_the_same((width, scale, _) in marks()) {
        let layout = Layout::of(crate::whole_pixels::whole(width * scale));

        for row in &layout.rows {
            let mirrored: Vec<(i16, i16)> = row.iter().rev().map(|(x, y)| (-x, *y)).collect();
            prop_assert_eq!(row, &mirrored);
            prop_assert_eq!(row[row.len() / 2].0, 0, "a dot on the middle line");
        }
    }

    #[test]
    fn the_fan_has_two_rows_of_dots_two_pixels_wide_or_one_and_its_turntable_shares_their_middle(
        (width, scale, _) in marks(),
    ) {
        let layout = Layout::of(crate::whole_pixels::whole(width * scale));
        let counts: Vec<usize> = layout.rows.iter().map(Vec::len).collect();

        prop_assert!(counts == [7, 11] && layout.dot >= 2 || counts == [7], "rows of {counts:?}, dots {} wide", layout.dot);
        match layout.turntable {
            Turntable::Ring { ring, line, pivot } => {
                prop_assert!(line >= 1 && pivot >= 1 && ring - 2 * line - pivot >= 2, "a ring of {ring}, {line} and {pivot}");
                prop_assert_eq!((ring % 2, pivot % 2), (layout.dot % 2, layout.dot % 2));
            }
            Turntable::Solid(across) => prop_assert_eq!(across % 2, layout.dot % 2),
        }
    }
}
