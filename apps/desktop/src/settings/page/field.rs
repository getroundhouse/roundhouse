use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};
use look::Typeset as _;

/// The widest a field grows, so a token's field isn't as wide as a wide window.
pub(super) const FIELDS_WIDTH: Pixels = px(560.0);

/// `entered` is done to the page's state `T` as Enter is pressed in it.
pub(super) struct Field {
    pub(super) input: Entity<InputState>,
    _entered: Subscription,
    _changed: Option<Subscription>,
}

impl Field {
    pub(super) fn new<T: 'static>(
        window: &mut Window,
        cx: &mut Context<T>,
        made: impl FnOnce(InputState) -> InputState,
        entered: fn(&mut T, &mut Window, &mut Context<T>),
    ) -> Field {
        let input = cx.new(|cx| made(InputState::new(window, cx)));
        let entered = cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                entered(this, window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        Field { input, _entered: entered, _changed: None }
    }

    pub(super) fn on_change<T: 'static>(
        self,
        window: &mut Window,
        cx: &mut Context<T>,
        changed: fn(&mut T, &mut Window, &mut Context<T>),
    ) -> Field {
        let changed = cx.subscribe_in(&self.input, window, move |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                changed(this, window, cx);
            }
        });
        Field { _changed: Some(changed), ..self }
    }

    /// Its text shows only as dots, and can't be copied from.
    pub(super) fn token<T: 'static>(
        window: &mut Window,
        cx: &mut Context<T>,
        entered: fn(&mut T, &mut Window, &mut Context<T>),
    ) -> Field {
        Field::new(window, cx, |input| input.masked(true), entered)
    }

    pub(super) fn filled(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
    }

    pub(super) fn value(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }
}

pub(super) enum Says {
    Plain(SharedString),
    /// A warning, for what's typed that may not be meant, which stops nothing.
    Warning(SharedString),
}

impl From<&'static str> for Says {
    fn from(said: &'static str) -> Self {
        Says::Plain(said.into())
    }
}

impl From<SharedString> for Says {
    fn from(said: SharedString) -> Self {
        Says::Plain(said)
    }
}

pub(super) fn labelled(
    called: &'static str,
    id: &'static str,
    input: &Entity<InputState>,
    says: impl Into<Says>,
    window: &Window,
    cx: &App,
) -> Div {
    captioned(called, id, setting_field(called, id, input), says, window, cx)
}

/// A setting's field, so it's regular size, as tall as the panel's buttons.
pub(super) fn setting_field(called: &'static str, id: &'static str, input: &Entity<InputState>) -> look::Field {
    look::field(id, input, look::FieldKind::Boxed, look::ControlSize::Regular).accessibility_label(called)
}

/// An assistive app calls it what it calls itself, and is told what's said under it.
pub(super) fn captioned(
    called: &'static str,
    id: &'static str,
    control: impl IntoElement,
    says: impl Into<Says>,
    window: &Window,
    cx: &App,
) -> Div {
    let colors = look::colors(cx);
    let (said, color) = match says.into() {
        Says::Plain(said) => (said, colors.text_faint),
        Says::Warning(said) => (said, colors.warning),
    };
    let says = div().id(SharedString::from(format!("{id}-says"))).role(Role::Label).aria_label(said.clone());
    v_flex()
        .w_full()
        .max_w(FIELDS_WIDTH)
        .gap(look::Space::Small)
        .child(div().emphasis().child(called))
        .child(control)
        .child(says.typeset(look::Type::Detail, window).text_color(color).child(said).test_support())
}
