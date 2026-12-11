use gpui_kit::component::ActiveTheme as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AbsoluteLength, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    Styled as _, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div, px,
};

use super::styles::EMPHASIS;
use super::{CodeLines, Type, Typeset as _, typeset_at};
use crate::dimensions::Reach;
use crate::{Combination, DrawnFor as _, Input, spec_table};

#[test]
fn the_specs_table_has_every_kind_of_text_in_order_as_the_app_sets_it() {
    let table: Vec<[String; 5]> = spec_table::rows("**Every kind of text, by its name.**");

    let set: Vec<[String; 5]> = Type::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, set, "docs/spec/look.md's table of the kinds of text, against crates/look/src/typography/mod.rs");
}

fn set_as(kind: Type, window: &Window, cx: &App) -> Div {
    match kind {
        Type::Code => div().typeset_code(window, cx),
        kind @ (Type::PageTitle | Type::Heading | Type::Body | Type::Detail | Type::Key | Type::KeyHeld) => {
            div().typeset(kind, window)
        }
    }
}

/// A window given `reach`, for text, which is sized as it's set.
fn a_window_at(reach: Reach, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let cx = cx.add_empty_window();
    cx.update(|window, _| Combination { reach, input: Input::Pointer }.give_to(window));
    cx
}

#[gpui_kit::test]
fn each_kind_sets_its_size_its_weight_and_its_lines_as_its_windows_reach_has_them(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    for reach in Reach::ALL {
        a_window_at(reach, cx).update(|window, cx| {
            for &kind in Type::ALL {
                let mut set = set_as(kind, window, cx);
                let (text, own) = (&set.style().text, kind.set_at(reach));

                assert_eq!(text.font_size, Some(own.size), "{kind:?} at {reach:?}");
                assert_eq!(text.font_weight, own.weight, "{kind:?} at {reach:?}");
                assert_eq!(text.line_height, own.line, "{kind:?} at {reach:?}");
            }
        });
    }
}

/// A line of body text in a part drawn for each reach, and two straight in the window: the window's, and a desk's as
/// the window's rem sizes it.
struct APartForEachReach;

impl Render for APartForEachReach {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let held = |id: &'static str| div().id(id).test_support().child("Words");
        let line = move |id: &'static str, window: &Window| held(id).typeset(Type::Body, window);
        div()
            .child(line("the window's", window))
            .child(typeset_at(held("a desk's, at the window's rem"), Type::Body, Reach::Desk))
            .child(Reach::Desk.around(move |window, _| line("a desk's", window)))
            .child(Reach::Handheld.around(move |window, _| line("a handheld's", window)))
    }
}

/// How tall each of [`APartForEachReach`]'s lines is in a window of an app at `reach`, in the order it draws them. The
/// window's rem is the theme's, as the kit's root sets it each frame.
fn lines_in_a_window_at(reach: Reach, cx: &mut TestAppContext) -> [Pixels; 4] {
    cx.update(|cx| crate::apply(Combination { reach, input: Input::Pointer }, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        window.set_rem_size(cx.theme().font_size);
        APartForEachReach
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        ["the window's", "a desk's, at the window's rem", "a desk's", "a handheld's"]
            .map(|id| window.find(id).bounds().size.height)
    })
}

#[gpui_kit::test]
fn text_set_in_a_part_drawn_for_another_reach_is_set_as_that_reach_has_it(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    let [own, _, desk, handheld] = lines_in_a_window_at(Reach::Desk, cx);
    assert_eq!(own, desk, "a desk's window sets its own text as a desk's part does");
    assert_eq!(Some(handheld.into()), Type::Body.set_at(Reach::Handheld).line, "the lines a handheld's body text has");
    assert!(desk < handheld, "a desk's are closer: {desk:?}");

    let [own, at_the_windows_rem, in_a_desks_part, in_a_handhelds_part] = lines_in_a_window_at(Reach::Handheld, cx);
    assert_eq!(own, handheld, "a handheld's window sets its own text as a handheld's part does");
    assert_eq!(in_a_handhelds_part, handheld);
    assert!(desk < at_the_windows_rem, "a handheld's rem is bigger, so it sets a desk's text bigger");
    assert_eq!(in_a_desks_part, desk, "a desk's part of a handheld's window has a desk's rem");
}

#[test]
fn only_a_keys_kinds_and_body_text_on_a_handheld_set_their_line_height() {
    for reach in [Reach::Desk, Reach::Handheld] {
        let key = Type::Key.set_at(reach).size;

        for &kind in Type::ALL {
            let own = match kind {
                Type::Key | Type::KeyHeld => Some(key.into()),
                Type::Body if reach == Reach::Handheld => Some(px(25.0).into()),
                Type::PageTitle | Type::Heading | Type::Body | Type::Detail | Type::Code => None,
            };
            assert_eq!(kind.set_at(reach).line, own, "{kind:?} at {reach:?}");
        }
    }
}

#[test]
fn every_kind_is_in_rems_at_a_desk() {
    for &kind in Type::ALL {
        assert!(matches!(kind.set_at(Reach::Desk).size, AbsoluteLength::Rems(_)), "{kind:?}");
    }
}

#[gpui_kit::test]
fn emphasis_is_medium_over_any_kind(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    a_window_at(Reach::Desk, cx).update(|window, cx| {
        for &kind in Type::ALL {
            let mut set = set_as(kind, window, cx).emphasis();

            assert_eq!(set.style().text.font_weight, Some(EMPHASIS), "{kind:?}");
        }
    });
}

#[gpui_kit::test]
fn only_code_names_a_font_the_one_the_kits_theme_names(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::COMPUTER, cx));

    a_window_at(Reach::Desk, cx).update(|window, cx| {
        for &kind in Type::ALL {
            let mut set = set_as(kind, window, cx);
            let named = set.style().text.font_family.clone();

            let code = (kind == Type::Code).then(|| cx.theme().mono_font_family.clone());
            assert_eq!(named, code, "{kind:?}");
        }
    });
}

/// Code set as the system font's kinds are would be in the window's font.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "typeset_code")]
fn code_is_only_set_with_typeset_code() {
    let _ = typeset_at(div(), Type::Code, Reach::Desk);
}

#[test]
fn the_specs_table_has_every_share_of_markdown_at_each_reach() {
    let table: Vec<[String; 3]> =
        spec_table::rows("**Markdown's headings and inline code, as shares of the text they're in,**");

    let at = |share: f32, reach| {
        let size = f32::from(Type::Body.set_at(reach).size.to_pixels(super::styles::rem(reach)) * share);
        format!("{}px", (size * 100.0).round() / 100.0)
    };
    let headings = (1..).zip(super::MARKDOWN_HEADINGS).map(|(level, share)| (format!("Heading {level}"), share));
    let shares: Vec<[String; 3]> = headings
        .chain([("Inline code".to_string(), super::INLINE_CODE)])
        .map(|(name, share)| [name, at(share, Reach::Desk), at(share, Reach::Handheld)])
        .collect();
    assert_eq!(table, shares, "docs/spec/look.md's table of Markdown's sizes, against crates/look/src/typography");
}

#[test]
fn the_specs_table_has_every_spacing_of_codes_lines_in_order() {
    let table: Vec<[String; 3]> = spec_table::rows("**How far apart code's lines are, by where it's read.**");

    let spaced: Vec<[String; 3]> = CodeLines::ALL.iter().map(|lines| lines.written()).collect();
    assert_eq!(table, spaced, "docs/spec/look.md's table of code's line heights, against crates/look/src/typography");
}
