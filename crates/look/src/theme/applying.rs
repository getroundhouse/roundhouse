use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::TextViewDefaults;
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::{App, Hsla, Pixels, Rgba};
use serde_json::{Map, Value, json};

use crate::colors::{Colors, Strength};
use crate::dimensions::{Combination, Reach, TheApps};
use crate::shape::Corner;
use crate::typography::{mono_size, rem};

/// How strongly what's under the pointer is washed, so it shows on whatever ground it's on.
pub(crate) const UNDER_POINTER: Strength = Strength::XXSoft;
pub(crate) const PRESSED: Strength = Strength::Soft;
pub(crate) const CHOSEN: Strength = Strength::XSoft;
// What's chosen is washed more than what's under the pointer, and less than what's pressed, so a row that's chosen
// reads as chosen with the pointer on another, as a borderless button that's on does.
const _: () = assert!(UNDER_POINTER.share() < CHOSEN.share() && CHOSEN.share() < PRESSED.share());

/// Sets up the app's theme, with the rem, code's size and the menu's and tooltip's sizes of `combination`'s reach,
/// which the kit holds once for the whole app. Going through the kit, rather than setting colours on the theme
/// directly, lets its other layers, such as rich text, pick the colours up too. Each window the app opens is given
/// `combination` with [`Combination::give_the_apps_to`].
pub fn apply(combination: Combination, cx: &mut App) {
    let reach = combination.reach;
    cx.set_global(TheApps(combination));
    crate::clock::start(cx);
    let colors = Colors::dark();
    let config = Rc::new(config(&colors, reach));
    cx.set_global(crate::Surfaces::from(&colors));
    cx.set_global(colors);
    if !cx.has_global::<Theme>() {
        Theme::change(ThemeMode::Dark, None, cx);
    }
    let theme = Theme::global_mut(cx);
    theme.dark_theme = config;
    theme.cursor_blink = theme.cursor_blink.with_idle_timeout(Duration::from_secs(10));
    Theme::change(ThemeMode::Dark, None, cx);
    // The kit gives every text view a highlighter for code blocks as it changes the theme, in its theme's colours, so
    // look's goes in after, and a reply's code is in a diff's colours.
    TextViewDefaults::global(cx).with_code_block_highlighter(crate::highlight::code_block).install(cx);
    let menus = crate::menus::style(crate::colors::colors(cx), reach);
    cx.set_global(menus);
    let tooltips = crate::tooltips::style(crate::colors::colors(cx), reach);
    cx.set_global(tooltips);
}

/// In the form the kit reads a theme's file in, since that's the only way to give it some of its colours, such as
/// `base.red`.
#[expect(clippy::expect_used, reason = "the theme is made here, and a test checks that the kit reads all of it")]
pub(super) fn config(colors: &Colors, reach: Reach) -> ThemeConfig {
    let kit: Map<String, Value> =
        kit_colors(colors).into_iter().map(|(key, value)| (key.to_string(), Value::String(value))).collect();
    serde_json::from_value(json!({
        "name": "Roundhouse Dark",
        "mode": "dark",
        "font.size": f32::from(rem(reach)),
        "mono_font.size": f32::from(mono_size(reach)),
        "radius": whole(Corner::Control.radius()),
        "radius.lg": whole(Corner::Card.radius()),
        "shadow": false,
        "colors": kit,
    }))
    .expect("the kit reads the theme")
}

/// The role whose value each had, and of those, the one nearest what the kit uses it for. A few are drawn only by the
/// kit's own parts, such as the text on its danger button, and have no role, so they're given here.
pub(crate) fn kit_colors(c: &Colors) -> Vec<(&'static str, String)> {
    [surfaces(c), controls(c), meanings(c)].concat()
}

fn surfaces(c: &Colors) -> Vec<(&'static str, String)> {
    vec![
        ("background", hex(c.pane)),
        ("foreground", hex(c.text)),
        ("border", hex(c.edge)),
        ("window.border", hex(c.edge)),
        ("muted.background", hex(c.inset)),
        ("muted.foreground", hex(c.text_muted)),
        ("secondary.background", hex(c.raised)),
        ("secondary.foreground", hex(c.text)),
        ("secondary.hover.background", hex(c.raised_hover)),
        ("secondary.active.background", hex(c.raised_pressed)),
        ("accent.background", hex(c.inline_code)),
        ("accent.foreground", hex(c.text)),
        ("overlay", hex(c.dim())),
        ("popover.background", hex(c.over)),
        ("popover.foreground", hex(c.text)),
        ("sidebar.background", hex(c.sidebar)),
        ("sidebar.foreground", hex(c.text)),
        ("sidebar.border", hex(c.edge)),
        ("sidebar.accent.background", hex(c.edge)),
        ("sidebar.accent.foreground", "#f6f3ef".into()),
        ("sidebar.primary.background", hex(c.main)),
        ("sidebar.primary.foreground", hex(c.on_main)),
        ("tab.background", hex(c.pane)),
        ("tab.active.background", hex(c.raised)),
        ("tab.foreground", hex(c.text_muted)),
        ("tab.active.foreground", hex(c.text)),
        ("tab_bar.background", hex(c.pane)),
        ("title_bar.background", hex(c.sidebar)),
        ("title_bar.border", hex(c.edge)),
        ("list.background", hex(c.pane)),
        ("list.hover.background", hex(UNDER_POINTER.of(c.text))),
        ("list.active.background", hex(c.edge)),
        ("list.active.border", "#00000000".into()),
        ("scrollbar.background", "#00000000".into()),
        ("scrollbar.thumb.background", hex(c.scroll_thumb())),
        ("scrollbar.thumb.hover.background", hex(c.scroll_thumb_hover())),
        ("skeleton.background", hex(c.raised)),
    ]
}

fn controls(c: &Colors) -> Vec<(&'static str, String)> {
    vec![
        ("primary.background", hex(c.main)),
        ("primary.foreground", hex(c.on_main)),
        ("primary.hover.background", hex(c.main_hover)),
        ("primary.active.background", hex(c.main_pressed)),
        ("button.background", hex(c.button)),
        ("button.foreground", hex(c.text)),
        ("button.hover.background", hex(c.raised_hover)),
        ("button.active.background", hex(c.raised_pressed)),
        ("button.primary.background", hex(c.main)),
        ("button.primary.foreground", hex(c.on_main)),
        ("button.primary.hover.background", hex(c.main_hover)),
        ("button.primary.active.background", hex(c.main_pressed)),
        ("button.ghost.hover.background", hex(UNDER_POINTER.of(c.text))),
        ("button.ghost.active.background", hex(PRESSED.of(c.text))),
        ("button.ghost.selected.background", hex(CHOSEN.of(c.text))),
        // An outlined button is clear at rest, so only its edge shows.
        ("button.outline.background", "#00000000".into()),
        ("button.outline.hover.background", hex(UNDER_POINTER.of(c.text))),
        ("button.outline.active.background", hex(PRESSED.of(c.text))),
        ("input.border", hex(c.control_edge)),
        // A toggle's knob is muted while it's off, so an off toggle still reads as one.
        ("switch.thumb.background", hex(c.pane)),
        ("switch.thumb.unchecked.background", hex(c.text_muted)),
        // A placeholder is a hint, so it takes the hints' colour.
        ("input.placeholder", hex(c.text_faint)),
        ("ring", hex(c.brand)),
        ("caret", hex(c.brand)),
        // The kit draws a theme's selection as it's given, so it's given the app's.
        ("selection.background", hex(c.selection())),
        ("link", hex(c.link)),
        ("link.hover", hex(c.link_hover)),
        ("link.active", hex(c.link_hover)),
    ]
}

/// The kit has fewer meanings than the app, so its green and yellow take the roles they had the value of.
fn meanings(c: &Colors) -> Vec<(&'static str, String)> {
    vec![
        ("danger.background", hex(c.error)),
        ("danger.foreground", "#fff1ef".into()),
        ("danger.hover.background", "#f2827a".into()),
        ("danger.active.background", "#dc5f55".into()),
        ("warning.background", hex(c.warning)),
        ("warning.foreground", hex(c.on_main)),
        ("success.background", hex(c.added)),
        ("success.foreground", "#0f1a12".into()),
        ("info.background", "#6aa6f8".into()),
        ("info.foreground", "#0d1420".into()),
        ("base.red", hex(c.error)),
        ("base.green", hex(c.added)),
        ("base.yellow", hex(c.modified)),
        ("base.blue", "#6aa6f8".into()),
        ("base.magenta", "#d58fd8".into()),
        ("base.cyan", "#5fc9d6".into()),
    ]
}

/// `#rrggbbaa` for a colour that isn't opaque, as the kit reads a colour.
pub fn hex(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let [r, g, b, a] = [r, g, b, a].map(byte);
    if a == u8::MAX { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a channel is between 0 and 1, so it rounds to a byte"
)]
fn byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a corner is a few whole pixels")]
fn whole(radius: Pixels) -> usize {
    f32::from(radius) as usize
}
