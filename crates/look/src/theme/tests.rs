use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme as _, try_parse_color};
use gpui_kit::{TestAppContext, VisualTestContext};

use super::{Colors, UNDER_POINTER, config, hex, kit_colors};
use crate::colors::colors;
use crate::shape::Corner;

#[gpui_kit::test]
fn the_caret_stays_visible_after_ten_idle_seconds_and_blinks_again_on_focus(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for device in [crate::Combination::COMPUTER, crate::Combination::PHONE] {
        cx.update(|cx| super::apply(device, cx));
        let (input, cx) = cx.add_window_view(|window, cx| {
            crate::Combination::give_the_apps_to(window, cx);
            InputState::new(window, cx)
        });
        cx.update(|window, cx| {
            window.activate_window();
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        let visible_after = |cx: &mut VisualTestContext, millis| {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(millis));
            cx.run_until_parked();
            cx.update(|window, cx| input.read(cx).show_cursor(window, cx))
        };

        assert!(visible_after(cx, 0));
        assert!(!visible_after(cx, 9_999));
        assert!(visible_after(cx, 1));
        assert!(visible_after(cx, 500), "the idle caret kept blinking on {device:?}");

        cx.update(|window, cx| window.blur(cx));
        cx.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        assert!(visible_after(cx, 0));
        assert!(!visible_after(cx, 500));
    }
}

/// A key the kit doesn't know, or a value it can't read, would leave the kit's default when the theme is applied.
#[test]
fn the_kit_reads_every_colour_its_given_as_its_given() {
    let colors = Colors::dark();
    let given: BTreeMap<String, String> =
        kit_colors(&colors).into_iter().map(|(key, value)| (key.to_string(), value)).collect();

    let read = serde_json::to_value(config(&colors, crate::Reach::Desk).colors).unwrap();

    let read: BTreeMap<String, String> = read
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
        .collect();
    assert_eq!(read, given);
    for (key, value) in &given {
        assert!(try_parse_color(value).is_ok(), "{key} is {value}, which the kit can't read");
    }
}

#[gpui_kit::test]
fn the_kits_theme_draws_with_the_apps_colours(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    cx.update(|cx| super::apply(crate::Combination::COMPUTER, cx));

    cx.update(|cx| {
        let (theme, colors) = (cx.theme(), colors(cx));
        assert_eq!(theme.background, colors.pane);
        assert_eq!(theme.muted_foreground, colors.text_muted);
        assert_eq!(theme.input_placeholder, colors.text_faint);
        assert_eq!(theme.switch_thumb, colors.pane);
        assert_eq!(theme.switch_thumb_unchecked, colors.text_muted);
        assert_eq!(theme.muted, colors.inset);
        assert_eq!(theme.border, colors.edge);
        assert_eq!(theme.warning, colors.warning);
        assert_eq!(theme.popover, colors.over);
        // The kit takes the list's wash and the selection as hexes, which hold their strength to the nearest byte.
        assert_eq!(hex(theme.list_hover), hex(UNDER_POINTER.of(colors.text)));
        assert_eq!(hex(theme.selection), hex(colors.selection()));
        assert_eq!(theme.ring, colors.brand);
        assert_eq!(theme.radius, Corner::Control.radius());
        assert_eq!(theme.radius_lg, Corner::Card.radius());
    });
}

/// The kit holds its theme once for the whole app, with no window to ask.
#[gpui_kit::test]
fn the_kits_theme_has_the_rem_and_codes_size_of_the_reach_the_app_gives(cx: &mut TestAppContext) {
    use crate::typography::{mono_size, rem};

    cx.update(gpui_kit::init);
    for reach in crate::Reach::ALL {
        cx.update(|cx| super::apply(crate::Combination { reach, input: crate::Input::Pointer }, cx));

        cx.update(|cx| {
            assert_eq!(cx.theme().font_size, rem(reach), "the rem at {reach:?}");
            assert_eq!(cx.theme().mono_font_size, mono_size(reach), "code at {reach:?}");
        });
    }
}

/// One named here would be missing on some platforms, where code would be set in a font that isn't monospaced.
#[test]
fn the_theme_leaves_codes_font_to_the_kit() {
    assert_eq!(config(&Colors::dark(), crate::Reach::Desk).mono_font_family, None);
}
