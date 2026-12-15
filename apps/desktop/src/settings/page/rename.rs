//! Keep an unfinished name local until the person submits it.
use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Div, Entity, ParentElement as _, SharedString, Styled as _, Subscription, Window, div, px,
};
use look::{ButtonKind, ControlSize, Space};

type Save = Rc<dyn Fn(String, &mut App)>;

struct Name {
    input: Entity<InputState>,
    original: String,
    save: Option<Save>,
    _events: Subscription,
}

impl Name {
    fn submit(&self, cx: &mut App) {
        let name = self.input.read(cx).value().trim().to_owned();
        if !name.is_empty()
            && name != self.original
            && let Some(save) = &self.save
        {
            save(name, cx);
        }
    }
}

pub(super) fn field(
    key: String,
    id: &'static str,
    saved: &str,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
    save: impl Fn(String, &mut App) + 'static,
) -> Div {
    let editing = window.use_keyed_state(key, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(saved.to_owned()));
        let events = cx.subscribe_in(&input, window, |this: &mut Name, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(cx);
            }
        });
        Name { input, original: saved.to_owned(), save: None, _events: events }
    });
    // A provider's other settings can change while this field has focus.
    let input = editing.update(cx, |s, _| {
        s.save = (!disabled).then(|| Rc::new(save) as Save);
        s.input.clone()
    });
    let value = input.read(cx).value();
    let control =
        look::field(id, &input, look::FieldKind::Boxed, ControlSize::Regular).accessibility_label("Name").off(disabled);
    h_flex().gap(Space::Small).child(div().w(px(204.0)).child(control)).children((value.as_ref() != saved).then(|| {
        look::button(SharedString::from(format!("save-{id}")), ButtonKind::Main, ControlSize::Regular, "Save")
            .off(disabled || value.trim().is_empty() || value.trim() == saved)
            .on_click(move |_, _, cx| editing.update(cx, |n, cx| n.submit(cx)))
    }))
}
