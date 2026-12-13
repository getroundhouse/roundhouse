use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::contrast::Contrast;
use super::made::Made;
use super::oklab::Oklab;
use super::palette::DARK;
use super::ramp::{Lightness, Stop};
use super::srgb::Srgb;
use super::{Color, Colors, Strength, Tint, hsla};
use crate::theme::hex;

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(17), failure_persistence: None, ..Config::default() })]

    #[test]
    fn any_colour_is_written_as_the_bytes_it_was_made_from(value: u32) {
        let written = hex(hsla(value));

        let digits = written.trim_start_matches('#');
        let read = u32::from_str_radix(digits, 16).unwrap();
        let read = if digits.len() == 6 { read << 8 | 0xff } else { read };
        prop_assert_eq!(read, value, "written {}", written);
    }

    #[test]
    fn any_colour_comes_back_from_oklab_as_itself(channels: [u8; 3]) {
        let color = Srgb(channels);

        prop_assert_eq!(Oklab::from(color).srgb(), color);
    }

    #[test]
    fn a_wash_at_none_is_what_it_is_over_and_at_all_is_itself(over: [u8; 3], under: [u8; 3]) {
        let (over, under) = (Srgb(over), Srgb(under));

        prop_assert_eq!(over.over(under, 0.0), under);
        prop_assert_eq!(over.over(under, 1.0), over);
    }

    #[test]
    fn text_reaches_the_contrast_it_is_made_for_and_little_more(wanted in 15.0..100.0_f64) {
        let page = DARK.greys.grey(DARK.page);

        let text = DARK.greys.text(Contrast(wanted), page);

        let Contrast(has) = Contrast::of(text, page);
        prop_assert!(has >= wanted, "Lc {has} for {wanted}");
        prop_assert!(has < wanted + 2.0, "Lc {has} for {wanted}");
    }

    #[test]
    fn any_supplied_colour_gives_readable_text_on_its_tinted_fill(value: u32) {
        let colors = Colors::dark();
        for surface in [colors.pane, colors.over] {
            let tint = Tint::on(hsla(value), surface);

            let fill = Srgb::from(surface.blend(tint.fill));
            prop_assert!(Contrast::of(tint.text.into(), fill) >= Contrast(60.0), "{tint:?}");
            prop_assert!((tint.text.a - 1.0).abs() < f32::EPSILON);
            prop_assert!((tint.edge.a - Strength::Strong.share()).abs() < f32::EPSILON);
            prop_assert!((tint.fill.a - Strength::Soft.share()).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn a_tint_reaches_the_contrast_it_is_made_for_and_little_more(wanted in 50.0..90.0_f64) {
        let page = DARK.greys.grey(DARK.page);

        let tint = DARK.tint(Contrast(wanted));

        let Contrast(has) = Contrast::of(tint, page);
        prop_assert!(has >= wanted, "Lc {has} for {wanted}");
        prop_assert!(has < wanted + 2.0, "Lc {has} for {wanted}");
    }
}

#[test]
fn a_role_named_by_itself_is_that_role_of_the_theme() {
    let colors = Colors::dark();

    assert_eq!(Color::text_muted().of(&colors), colors.text_muted);
    assert_eq!(Color::pr_merged().of(&colors), colors.pr_merged);
    assert_ne!(Color::text_muted().of(&colors), Color::text().of(&colors));
}

/// The Oklab values match the ones CSS Color 4 gives.
#[test]
fn oklab_is_as_css_gives_it() {
    let given = [
        (0xff_0000, [0.627_96, 0.224_86, 0.125_85]),
        (0x00_ff00, [0.866_44, -0.233_89, 0.179_50]),
        (0x00_00ff, [0.452_01, -0.032_46, -0.311_53]),
        (0xff_ffff, [1.0, 0.0, 0.0]),
    ];

    for (hex, [l, a, b]) in given {
        let made = Oklab::from(Srgb::from_hex(hex));
        let close = |made: f64, given: f64| (made - given).abs() < 0.000_01;
        assert!(close(made.l, l) && close(made.a, a) && close(made.b, b), "{hex:06x}: {made:?}");
    }
}

/// Contrast matches APCA's own tests of 0.0.98G-4g, dark on light and light on dark.
#[test]
fn contrast_is_as_apca_gives_it() {
    let given = [
        (0x88_8888, 0xff_ffff, 63.056_469_930_209_424),
        (0xff_ffff, 0x88_8888, 68.541_464_366_449_62),
        (0x00_0000, 0xaa_aaaa, 58.146_262_578_561_334),
        (0xaa_aaaa, 0x00_0000, 56.241_133_368_397_42),
        (0x11_2233, 0xdd_eeff, 91.668_308_114_816_31),
        (0xdd_eeff, 0x11_2233, 93.067_700_494_842_75),
    ];

    for (text, page, lc) in given {
        let Contrast(made) = Contrast::of(Srgb::from_hex(text), Srgb::from_hex(page));
        assert!((made - lc).abs() < 1e-9, "#{text:06x} on #{page:06x}: {made}");
    }
}

/// Each grey is within a fifth of a step of the lightness it's planned at, once it's rounded to bytes.
#[test]
fn the_greys_are_evenly_spaced_in_lightness() {
    let ramp = DARK.greys;
    let step = (ramp.lightest.0 - ramp.darkest.0) / f64::from(ramp.stops - 1);

    for stop in 0..ramp.stops {
        let Lightness(planned) = Lightness(ramp.darkest.0 + f64::from(stop) * step);
        let made = Oklab::from(ramp.grey(Stop(stop))).l;
        assert!((made - planned).abs() < step / 5.0, "stop {stop}: {made} for {planned}");
    }
}

#[test]
fn every_role_that_is_a_grey_is_under_its_stop_of_the_ramp_and_no_other() {
    let colors = Colors::dark();

    let greys = colors.greys();

    assert_eq!(greys.len(), usize::from(DARK.greys.stops));
    assert_eq!(greys[0].roles, ["pane", "dialog"], "the pane is the darkest, and a dialog is its colour");
    for grey in &greys {
        for name in &grey.roles {
            let role = colors.roles().into_iter().find(|role| role.name == *name).unwrap();
            assert_eq!(role.color, grey.color, "{name}");
        }
    }
    let under_a_stop = greys.iter().map(|grey| grey.roles.len()).sum::<usize>();
    let made_grey = colors.roles().iter().filter(|role| matches!(role.made, Made::Grey(_))).count();
    assert_eq!(under_a_stop, made_grey);
}

#[test]
fn a_role_says_which_way_it_is_made() {
    let roles = Colors::dark().roles();
    let ways = |name: &str| {
        let role = roles.iter().find(|role| role.name == name).unwrap();
        [role.text_contrast().is_some(), role.tint_contrast().is_some(), role.wash().is_some()]
    };

    assert_eq!(ways("text_muted"), [true, false, false]);
    assert_eq!(ways("link"), [false, true, false]);
    assert_eq!(ways("prompt"), [false, false, true]);
    assert_eq!(ways("pane"), [false, false, false], "a grey");
    assert_eq!(ways("brand"), [false, false, false], "a fixed colour");
}

#[test]
fn every_strength_is_some_of_its_colour_and_more_than_the_one_before_it() {
    for &strength in Strength::ALL {
        assert!(strength.share() > 0.0 && strength.share() < 1.0, "{strength:?}");
    }
    for pair in Strength::ALL.windows(2) {
        assert!(pair[0].share() < pair[1].share(), "{:?} is stronger than {:?}", pair[1], pair[0]);
    }
}

#[test]
fn a_role_at_a_strength_is_that_share_of_it() {
    let added = Colors::dark().added;

    for &strength in Strength::ALL {
        let drawn = strength.of(added);
        assert_eq!((drawn.h, drawn.s, drawn.l), (added.h, added.s, added.l), "{strength:?}");
        assert!((drawn.a - strength.share()).abs() < f32::EPSILON, "{strength:?}");
        assert!((strength.of_fading(added, 0.5).a - strength.share() / 2.0).abs() < f32::EPSILON, "{strength:?}");
        assert_eq!(strength.of_fading(added, 0.0).a, 0.0, "{strength:?}");
    }
}

#[test]
fn a_tint_keeps_the_supplied_hue_and_limits_glare() {
    let pane = Colors::dark().pane;
    let tint = Tint::on(gpui_kit::hsla(0.15, 0.97, 0.5, 1.0), pane);

    assert!((tint.text.h - 0.15).abs() < f32::EPSILON);
    assert!((tint.text.s - 0.75).abs() < f32::EPSILON);
    assert!((tint.text.l - 0.72).abs() < f32::EPSILON);
}

#[test]
fn a_pale_tint_is_held_back_and_a_purple_one_gets_lighter_text() {
    let pane = Colors::dark().pane;
    let green = Tint::on(hsla(0xd4ed_daff), pane);
    let purple = Tint::on(hsla(0x6429_bcff), pane);

    assert_eq!(hex(green.text), "#bee4c7");
    assert_eq!(hex(purple.text), "#c4a9ec");
}
