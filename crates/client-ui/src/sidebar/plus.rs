use gpui_kit::base::motion::transition;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::{
    AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, Stateful, StatefulInteractiveElement as _, Styled as _, TextRun, Window, div, font, px,
};
use look::{Button, ButtonKind, ControlSize, IconSizing as _, Space};

struct State {
    focus: FocusHandle,
    hovered: bool,
}

#[must_use]
pub struct WorkspacePlus {
    area: Stateful<Div>,
    button: Button,
}

pub fn workspace_plus(id: ElementId, width: Pixels, window: &mut Window, cx: &mut App) -> WorkspacePlus {
    let state = window
        .use_keyed_state(id.clone(), cx, |_, cx| State { focus: cx.focus_handle().tab_stop(true), hovered: false });
    let State { focus, hovered } = state.read(cx);
    let reveal = *hovered || (focus.is_focused(window) && window.last_input_was_keyboard());
    let focus = focus.clone();
    let progress = transition(id.clone(), f32::from(reveal), look::motion::fade(), window, cx);
    let button = button(id.clone(), width, progress, window, cx).track_focus(&focus);
    // GPUI reports a leave on the first move during a click. Track the whole button on an element that takes no press.
    let area = div().id(ElementId::NamedChild(id.into(), "area".into())).flex_none().on_hover(window.listener_for(
        &state,
        |state, hovered: &bool, _, cx| {
            state.hovered = *hovered;
            cx.notify();
        },
    ));
    WorkspacePlus { area, button }
}

impl WorkspacePlus {
    pub fn button(self, configure: impl FnOnce(Button) -> Button) -> AnyElement {
        self.area.child(configure(self.button)).into_any_element()
    }
}

pub(super) fn button(id: ElementId, width: Pixels, progress: f32, window: &Window, cx: &App) -> Button {
    let size = ControlSize::Small;
    let kind = ButtonKind::Quiet;
    let button = if progress > 0.0 {
        // At the narrow end, leave the section's icon and the start of its name in view.
        let words = if width < px(250.0) { "Workspace" } else { "New workspace" };
        let text = size.text();
        let run = TextRun { len: words.len(), font: font(text.family(cx)), ..TextRun::default() };
        let label = window.text_system().layout_line(words, text.size(window), &[run], None);
        let icon = size.icon_with_words();
        let full = size.padding() * 2.0 + label.width.ceil() + Space::XSmall.size() + icon.size(window);
        let square = size.height(window);
        look::button(id, kind, size, words)
            .width(square + (full - square) * progress)
            .words_opacity(progress)
            .after(Icon::new(IconName::Plus).sized(icon, window))
    } else {
        look::icon_button(id, kind, size, IconName::Plus)
    };
    button.accessibility_label("New workspace")
}
