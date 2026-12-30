use gpui_kit::component::IconName;
use gpui_kit::component::button::Button as KitButton;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    App, Context, CursorStyle, DefiniteLength, InteractiveElement as _, IntoElement, Length, ParentElement as _,
    Pixels, Render, Styled as _, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div, px, size,
};

use super::{Button, ButtonKind, Side, Sizing as _, button, icon_button, stop_button};
use crate::dimensions::Reach;
use crate::{Combination, ControlSize, DrawnFor as _, Input, Width, spec_table};

/// A window at a desk's reach, for what's sized as it's drawn.
fn at_a_desk(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let cx = cx.add_empty_window();
    cx.update(|window, cx| Combination::give_the_apps_to(window, cx));
    cx
}

#[gpui_kit::test]
fn a_button_with_words_is_as_tall_as_its_size_with_its_room_at_each_end(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, _| {
        for &size in ControlSize::ALL {
            let mut sized = KitButton::new("words").sized(size, window);
            let style = sized.style();

            assert_eq!(style.size.height, Some(Length::from(size.height(window))), "{size:?}");
            assert_eq!(style.size.width, None, "{size:?}: as wide as its words");
            let room = Some(DefiniteLength::from(size.padding()));
            assert_eq!([style.padding.left, style.padding.right], [room; 2], "{size:?}");
        }
    });
}

#[gpui_kit::test]
fn a_button_thats_only_an_icon_is_a_square_of_its_size_with_no_room_taken(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, _| {
        for &size in ControlSize::ALL {
            let mut sized = KitButton::new("icon").sized_square(size, window);
            let style = sized.style();

            let side = Some(Length::from(size.height(window)));
            assert_eq!([style.size.width, style.size.height], [side; 2], "{size:?}");
            let none = Some(DefiniteLength::from(px(0.0)));
            let padding = &style.padding;
            assert_eq!([padding.top, padding.right, padding.bottom, padding.left], [none; 4], "{size:?}");
        }
    });
}

#[test]
fn the_specs_table_has_every_kind_of_button_in_order() {
    let table: Vec<[String; 1]> = spec_table::rows("**Every kind of button, by its name.**");

    let kinds: Vec<[String; 1]> = ButtonKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(
        table, kinds,
        "docs/spec/components.md's table of kinds of button, against crates/look/src/controls/kinds.rs"
    );
}

#[gpui_kit::test]
fn a_button_has_the_hand_only_while_a_press_does_something(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, cx| {
        let cursor = |button: Button| button.drawn(window, cx).style().mouse_cursor;
        let made = || button("words", ButtonKind::Borderless, ControlSize::Small, "Add");

        assert_eq!(cursor(made()), Some(CursorStyle::PointingHand));
        assert_eq!(
            cursor(icon_button("icon", ButtonKind::Main, ControlSize::Small, IconName::Plus)),
            Some(CursorStyle::PointingHand)
        );
        assert_eq!(cursor(made().off(true)), None, "off");
        assert_eq!(cursor(made().waiting(true)), None, "waiting");
    });
}

#[gpui_kit::test]
fn quiet_and_faint_buttons_differ_until_they_are_off(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, cx| {
        let colors = crate::colors::colors(cx).clone();
        let words =
            |kind, off| button("words", kind, ControlSize::Small, "Add").off(off).drawn(window, cx).style().text.color;

        assert_eq!(words(ButtonKind::Quiet, false), Some(colors.text_muted));
        assert_eq!(words(ButtonKind::Faint, false), Some(colors.text_faint));
        assert_eq!(words(ButtonKind::Borderless, false), None, "the kit's colour");
        #[expect(clippy::disallowed_methods, reason = "off buttons show muted text at half opacity")]
        let faded = colors.text_muted.opacity(0.5);
        for &kind in ButtonKind::ALL {
            assert_eq!(words(kind, true), Some(faded), "{kind:?} off");
        }
    });
}

/// A button takes its size as it's drawn, which is after whoever made it asked for a width.
#[gpui_kit::test]
fn a_width_asked_of_a_button_is_kept_over_its_sizes_own(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, cx| {
        let size = ControlSize::Regular;
        let tall = Some(Length::from(size.height(window)));
        let made = || icon_button("icon", ButtonKind::Borderless, size, IconName::Plus);
        let drawn = |button: Button| button.drawn(window, cx).style().size.clone();

        let own = drawn(made());
        assert_eq!([own.width, own.height], [tall; 2]);
        let asked = drawn(made().width(px(200.0)));
        assert_eq!([asked.width, asked.height], [Some(Length::from(px(200.0))), tall]);
        let full = drawn(made().full_width());
        assert_eq!([full.width, full.height], [Some(gpui_kit::relative(1.0).into()), tall]);
    });
}

#[gpui_kit::test]
fn a_button_stands_out_by_its_room_on_the_sides_asked(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, cx| {
        let size = ControlSize::Small;
        let margins = |button: Button| {
            let margin = button.drawn(window, cx).style().margin.clone();
            [margin.top, margin.right, margin.bottom, margin.left]
        };
        let out = |by: gpui_kit::Pixels| Some(Length::from(-by));

        let words = button("words", ButtonKind::Borderless, size, "Add").stands_out(&[Side::Left, Side::Right]);
        assert_eq!(margins(words), [None, out(size.padding()), None, out(size.padding())]);
        let icon = icon_button("icon", ButtonKind::Borderless, size, IconName::Plus).stands_out(&[Side::Top]);
        assert_eq!(margins(icon), [out(size.inset(window)), None, None, None]);
    });
}

/// One with words, one that's only an icon and one that stops.
fn three(cx: &App) -> Vec<Button> {
    let size = ControlSize::Regular;
    vec![
        button("words", ButtonKind::Borderless, size, "Add"),
        icon_button("icon", ButtonKind::Borderless, size, IconName::Plus),
        stop_button("stop", size, cx),
    ]
}

fn part(id: &'static str, buttons: Vec<Button>) -> impl IntoElement {
    div().id(id).test_support().flex().flex_col().items_start().children(buttons)
}

/// A desk's window with a part of it drawn for a handheld. Both parts' buttons are made before either is drawn.
struct AtBothReaches;

impl Render for AtBothReaches {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (desk, handheld) = (three(cx), three(cx));
        div().child(part("a desk", desk)).child(Reach::Handheld.around(move |_, _| part("a handheld", handheld)))
    }
}

#[gpui_kit::test]
fn a_button_made_before_its_drawn_takes_the_size_of_the_reach_its_drawn_for(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        AtBothReaches
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let reaches = [("a desk", Reach::Desk), ("a handheld", Reach::Handheld)];
    let tall = reaches.map(|(_, reach)| ControlSize::Regular.height_at(reach));
    assert_ne!(tall[0], tall[1]);

    for ((part, _), tall) in reaches.into_iter().zip(tall) {
        let drawn =
            cx.update(|window, _| ["words", "icon", "stop"].map(|id| window.within(part).find(id).bounds().size));
        assert_eq!(drawn[0].height, tall, "{part}: with words");
        assert_eq!(drawn[1..], [size(tall, tall); 2], "{part}: only an icon, and the one that stops");
    }
    // A square is painted in several pieces, each to a whole pixel of the screen.
    let mut squares: Vec<Pixels> = cx.update(|window, cx| {
        let fill: gpui_kit::Background = crate::surfaces(cx).on_main.into();
        let quads = window.painted_quads();
        let squares = quads.iter().filter(|quad| quad.background == fill);
        squares.map(|quad| px(quad.bounds.size.width.0 / window.scale_factor())).collect()
    });
    squares.dedup();
    let near = squares.iter().zip(tall).all(|(square, tall)| (*square - tall * (5.0 / 12.0)).abs() < px(0.5));
    assert!(squares.len() == 2 && near, "the square in each one that stops: {squares:?}");
}

/// Open, beside what it acts on, and Show, which has no icon, drawn for each width.
struct ForEachWidth;

impl Render for ForEachWidth {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let beside =
            |id, words| button(id, ButtonKind::Outlined, ControlSize::Small, words).only_its_icon_when_compact();
        div().children(Width::ALL.map(|width| {
            let buttons =
                vec![beside("open", "Open").icon(gpui_kit::assets::IconName::ArrowUpRight), beside("show", "Show")];
            width.around(move |_, _| part(width.name(), buttons))
        }))
    }
}

#[gpui_kit::test]
fn a_button_beside_what_it_acts_on_shows_only_its_icon_in_a_compact_layout(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(Combination::PHONE, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        ForEachWidth
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tall = ControlSize::Small.height_at(Reach::Handheld);

    let [compact, regular, wide] = cx.update(|window, _| {
        Width::ALL.map(|width| {
            let part = window.within(width.name());
            let open = part.find("open");
            (open.bounds().size, open.label().map(str::to_string), part.find("show").bounds().size.width)
        })
    });

    assert_eq!(compact.0, size(tall, tall), "only its icon");
    assert_eq!(compact.1.as_deref(), Some("Open"), "an assistive app calls it by its words");
    assert!(regular.0.width > tall && wide.0.width > tall, "its words: {regular:?}, {wide:?}");
    assert_eq!(compact.2, wide.2, "one with no icon keeps its words");
}

/// Alone in a window, so the only raised fill painted is its tooltip's.
struct Resting;

impl gpui_kit::Render for Resting {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        use gpui_kit::ParentElement as _;
        gpui_kit::div()
            .p(px(40.0))
            .child(button("says", ButtonKind::Borderless, ControlSize::Regular, "Add").tooltip("Adds one"))
    }
}

#[gpui_kit::test]
fn a_button_says_what_it_does_while_the_pointer_rests_on_it_and_not_under_touch(cx: &mut TestAppContext) {
    use gpui_kit::{AppContext as _, VisualTestContext};

    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    for (input, shown) in [(Input::Pointer, true), (Input::Touch, false)] {
        let window = cx.add_window(|window, cx| {
            Combination { reach: Reach::Desk, input }.give_to(window);
            let view = cx.new(|_| Resting);
            gpui_kit::component::Root::new(view, window, cx)
        });
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));

        cx.simulate_mouse_move(gpui_kit::point(px(50.0), px(50.0)), None, gpui_kit::Modifiers::default());
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        let tooltip = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let over: gpui_kit::Background = crate::colors::colors(cx).over.into();
            window.painted_quads().iter().any(|quad| quad.background == over)
        });

        assert_eq!(tooltip, shown, "{input:?}");
    }
}

struct Actions(gpui_kit::FocusHandle);

impl Render for Actions {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let save = button("save", ButtonKind::Main, ControlSize::Regular, "Save").on_click(|_, _, _| {});
        let review = button("review", ButtonKind::Outlined, ControlSize::Regular, "Review").track_focus(&self.0);
        div().p(px(40.0)).child(save).child(review)
    }
}

#[gpui_kit::test]
fn the_main_fill_follows_the_pointer_and_the_keyboard_edge_follows_focus(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, point};

    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::COMPUTER, cx));
    let (view, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        Actions(cx.focus_handle())
    });
    let check = |cx: &mut VisualTestContext, fill: fn(&crate::Surfaces) -> gpui_kit::Hsla, focus| {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let quads = window.painted_quads();
            let expected: gpui_kit::Background = fill(crate::surfaces(cx)).into();
            assert!(quads.iter().any(|quad| quad.background == expected), "expected {expected:?}");
            let edge = crate::colors(cx).brand;
            assert_eq!(quads.iter().any(|quad| quad.border_color == edge), focus);
        });
    };
    check(cx, |s| s.main, false);
    let over = point(px(50.0), px(50.0));
    cx.simulate_mouse_move(over, None, Modifiers::default());
    check(cx, |s| s.main_hover, false);
    cx.simulate_mouse_down(over, MouseButton::Left, Modifiers::default());
    check(cx, |s| s.main_pressed, false);
    cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::default());
    check(cx, |s| s.main_hover, false);
    cx.simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::default());
    cx.simulate_keystrokes("a");
    cx.update(|window, cx| view.read(cx).0.clone().focus(window, cx));
    check(cx, |s| s.main, true);
    cx.update(Window::blur);
    check(cx, |s| s.main, false);
}

#[gpui_kit::test]
fn a_pending_action_keeps_the_padding_of_a_borderless_button(cx: &mut TestAppContext) {
    at_a_desk(cx).update(|window, cx| {
        for size in [ControlSize::Small, ControlSize::Regular] {
            let mut pending = super::pending_action(
                "approval",
                size,
                "Waiting for approval",
                gpui_kit::assets::IconName::ArrowUpRight,
                window,
                cx,
            )
            .drawn(window, cx);
            let mut plain = button("plain", ButtonKind::Borderless, size, "Open").drawn(window, cx);
            assert_eq!(pending.style().padding.left, plain.style().padding.left);
            assert_eq!(pending.style().padding.right, plain.style().padding.right);
            assert_eq!(pending.style().text.color, Some(crate::colors(cx).current));
        }
    });
}
