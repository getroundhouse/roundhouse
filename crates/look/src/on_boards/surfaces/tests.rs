use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, Entity, IntoElement, Render, TestAppContext, Window, px};

use crate::colors::lc;
use crate::{Colors, Combination, ControlSize, EDGE, FieldKind, Space, Surfaces, colors, field};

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
fn a_status_has_a_quieter_edge_than_a_lighter_panel() {
    let c = Colors::dark();
    let s = Surfaces::from(&c);
    assert!(c.inset.l < s.status_edge.l && s.status_edge.l < s.panel_edge.l);
    assert!(s.panel_edge.l < c.edge.l);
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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        field("name", &self.0, FieldKind::Boxed, ControlSize::Large)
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
            let focused = crate::surfaces(cx).field_focus;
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

struct Sample(crate::ButtonKind, super::ButtonState);

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::{ParentElement as _, Styled as _};

        // Keep the window’s pointer at the origin clear of the control.
        gpui_kit::div().p(Space::Large).child(super::button_sample(self.0, ControlSize::Regular, self.1))
    }
}

#[gpui_kit::test]
fn a_waiting_main_action_loses_its_fill_and_focus_replaces_an_existing_edge(cx: &mut TestAppContext) {
    use super::ButtonState;
    use crate::ButtonKind;

    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::COMPUTER, cx));
    for (kind, state) in [
        (ButtonKind::Main, ButtonState::Waiting),
        (ButtonKind::Outlined, ButtonState::Focus),
        (ButtonKind::Edged, ButtonState::Focus),
    ] {
        let (_, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Sample(kind, state)
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let quads = window.painted_quads();
            let c = colors(cx);
            if matches!(state, ButtonState::Waiting) {
                // The kit dims the whole button while showing progress.
                let painted = |fill: gpui_kit::Hsla| {
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "match the kit's loading opacity in the painted frame"
                    )]
                    let dimmed: gpui_kit::Background = fill.opacity(0.8).into();
                    quads.iter().any(|quad| quad.background == dimmed)
                };
                assert!(painted(c.button));
                assert!(!painted(c.main));
                assert!(!painted(Surfaces::from(c).main));
            } else {
                assert!(quads.iter().any(|quad| quad.border_color == c.brand), "{kind:?}");
            }
        });
    }
}
