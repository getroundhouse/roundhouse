use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, Entity, IntoElement, Render, TestAppContext, Window, px};

use super::palette::Surfaces;
use crate::colors::lc;
use crate::{Colors, Combination, ControlSize, EDGE, FieldKind, Space, colors, field};

#[test]
fn the_same_ink_reads_on_every_enabled_fill() {
    let c = Colors::dark();
    let s = Surfaces::from(&c);
    for fill in [s.main, s.main_hover, s.main_pressed] {
        assert!((fill.a - 1.0).abs() < f32::EPSILON);
        assert!(lc(s.on_main, fill) >= 70.0);
    }
    assert!(lc(s.on_main, s.main_hover) < 72.0);
}

#[test]
fn a_panel_is_quieter_than_a_raised_control_and_the_prompt_is_quieter_than_the_action() {
    let c = Colors::dark();
    let s = Surfaces::from(&c);
    assert!(c.over.l < s.panel.l && s.panel.l < c.raised.l);
    assert!(c.pane.l < s.prompt.l && s.prompt.l < s.main.l);
    assert!(s.main_pressed.l < s.main.l && s.main.l < s.main_hover.l);
}

struct Name(Entity<InputState>);

impl Render for Name {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = field("name", &self.0, FieldKind::Boxed, ControlSize::Large);
        Surfaces::from(colors(cx)).boxed(name, window, cx).into_any_element()
    }
}

#[gpui_kit::test]
fn the_field_edge_changes_with_focus_and_the_selected_name_and_caret_stay_centred(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for device in [Combination::COMPUTER, Combination::PHONE] {
        cx.update(|cx| crate::apply(device, cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            window.set_rem_size(cx.theme().font_size);
            let name = cx.new(|cx| InputState::new(window, cx).default_value("Project settings"));
            name.update(cx, |input, cx| {
                input.select_all(window, cx);
                input.focus(window, cx);
            });
            Name(name)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| {
            let frame = window.find("name").bounds();
            let focused = Surfaces::from(colors(cx)).field_focus;
            assert!(window.painted_quads().iter().any(|quad| quad.border_color == focused));
            let input = view.read(cx).0.read(cx);
            let text = input.text_bounds().unwrap();
            let (caret, height) = input.cursor_layout().unwrap();
            assert_eq!(text.left() - frame.left(), Space::Medium.size() + EDGE);
            assert_eq!(text.size.height, height);
            assert_eq!(height, ControlSize::Large.text().lines(1.25, window));
            for centre in [text.center().y, caret.center().y] {
                assert!((centre - frame.center().y).abs() <= px(0.5), "{device:?} at {centre:?} in {frame:?}");
            }
            window.blur(cx);
            window.draw(cx).clear(cx);
            let quads = window.painted_quads();
            assert!(quads.iter().any(|quad| quad.border_color == colors(cx).control_edge));
            assert!(!quads.iter().any(|quad| quad.border_color == focused));
            assert_eq!(view.read(cx).0.read(cx).text_bounds(), Some(text));
        });
    }
}
