//! Both retries send the same prompt. The arrow changes which conversation receives it.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, App, Div, ElementId, InteractiveElement as _, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{
    ButtonKind, CardKind, ControlSize, Corner, Lined as _, Menu, Shaped as _, Space, Type, Typeset as _, Width,
};

const REBUILD: &str = "Rebuild context and retry";
const HINT: &str = "An earlier message in this conversation may be causing the error.";
pub(crate) const REBUILT: &str = "Context rebuilt from this chat";

#[derive(Clone, Copy)]
pub enum RetryContext {
    Current,
    Fresh,
}

type Handler = Rc<dyn Fn(RetryContext, &mut App)>;

#[derive(Clone)]
#[must_use]
pub struct RetryControls {
    id: u64,
    open: bool,
    fresh: bool,
    handler: Option<Handler>,
}

pub fn retry_controls(id: u64) -> RetryControls {
    RetryControls { id, open: false, fresh: true, handler: None }
}

impl RetryControls {
    pub fn on_retry(mut self, handler: impl Fn(RetryContext, &mut App) + 'static) -> Self {
        self.handler = Some(Rc::new(handler));
        self
    }

    pub(super) fn allow_fresh(mut self, fresh: bool) -> Self {
        self.fresh = fresh;
        self
    }

    pub fn menu_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn menu(&self, menu: Menu) -> Menu {
        let row = look::menu_row(REBUILD).icon(Lucide::RotateCw);
        let Some(handler) = self.handler.clone() else { return menu.row(row) };
        menu.row(row.on_choose(move |_, cx| handler(RetryContext::Fresh, cx)))
    }

    pub fn buttons(&self, size: ControlSize, window: &Window, cx: &App) -> Div {
        if !self.fresh {
            let retry = look::button(self.id("retry"), ButtonKind::Edged, size, "Retry");
            return div().flex_none().child(self.action(retry, RetryContext::Current));
        }
        let colors = look::colors(cx);
        let retry = look::button(self.id("retry"), ButtonKind::Borderless, size, "Retry");
        let arrow = look::icon_button(self.id("retry-options"), ButtonKind::Borderless, size, Lucide::ChevronDown)
            .accessibility_label("Retry options")
            .on(self.open);
        let targets = h_flex()
            .flex_none()
            .h(size.height(window))
            .corners(Corner::Control)
            .bg(colors.button)
            .border(look::EDGE)
            .border_color(colors.control_edge)
            .child(self.action(retry, RetryContext::Current))
            .child(look::line().down());
        if self.handler.is_none() {
            return targets.child(arrow);
        }
        let controls = self.clone();
        targets.child(arrow.menu(Anchor::TopRight, move |menu, _, _| controls.menu(menu)))
    }

    pub fn with_message(&self, words: Div, suggest_fresh: bool, window: &Window, cx: &App) -> Div {
        let action = self.buttons(ControlSize::Large, window, cx);
        if self.fresh && suggest_fresh {
            v_flex().gap(Space::Medium).child(words).child(self.hint(action, window, cx))
        } else if Width::of(window) == Width::Compact {
            v_flex().gap(Space::Medium).child(words).child(h_flex().justify_end().child(action))
        } else {
            h_flex().gap(Space::Large).items_end().child(words.flex_1().min_w_0()).child(action)
        }
    }

    fn hint(&self, action: Div, window: &Window, cx: &App) -> Div {
        let words = div().id(self.id("retry-suggestion")).role(Role::Label).aria_label(HINT).child(HINT).test_support();
        let restart = look::button(self.id("fresh-context"), ButtonKind::Outlined, ControlSize::Large, REBUILD);
        let controls = h_flex()
            .gap(Space::Small)
            .flex_wrap()
            .justify_end()
            .child(self.action(restart, RetryContext::Fresh))
            .child(action);
        let row = if Width::of(window) == Width::Compact {
            v_flex().gap(Space::Medium).child(words).child(controls)
        } else {
            h_flex().gap(Space::Large).child(words.min_w_0().flex_1()).child(controls)
        };
        row.pt(Space::Medium).line_over_on(CardKind::Stopped, cx)
    }

    fn id(&self, name: &'static str) -> ElementId {
        ElementId::NamedInteger(name.into(), self.id)
    }

    fn action(&self, button: look::Button, context: RetryContext) -> look::Button {
        let Some(handler) = self.handler.clone() else { return button };
        button.on_click(move |_, _, cx| handler(context, cx))
    }
}

pub fn fresh_context(id: impl Into<ElementId>, window: &Window, cx: &App) -> look::Line {
    let mark = div()
        .id(id)
        .role(Role::Label)
        .aria_label(REBUILT)
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_faint)
        .child(REBUILT)
        .test_support();
    look::line().middle(mark)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{
        Context, ElementId, IntoElement, Modifiers, ParentElement as _, Render, TestAppContext, Window, div,
    };
    use look::Combination;

    use super::RetryContext::{Current, Fresh};
    use super::{REBUILD, RetryContext, retry_controls};

    struct Card(Rc<RefCell<Vec<RetryContext>>>);

    impl Render for Card {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let choices = self.0.clone();
            let retry = retry_controls(9).on_retry(move |which, _| choices.borrow_mut().push(which));
            look::card(look::CardKind::Stopped, look::CardWidth::Fills).child(retry.with_message(
                div().child("Bad input"),
                true,
                window,
                cx,
            ))
        }
    }

    #[gpui_kit::test]
    fn the_arrow_only_opens_the_menu_and_both_fresh_actions_send_the_same_choice(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(Combination::COMPUTER, cx));
        let choices = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Card(choices.clone())
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        for name in ["retry", "fresh-context", "retry-options"] {
            let id = ElementId::NamedInteger(name.into(), 9);
            let center = cx.update(|window, _| window.find(id).bounds().center());
            cx.simulate_click(center, Modifiers::default());
            cx.run_until_parked();
        }
        assert!(matches!(&choices.borrow()[..], [Current, Fresh]));
        let center = cx.update(|window, _| {
            let menu = ElementId::Name("popup-menu".into());
            let item = window.find_all_by_label(REBUILD).into_iter().find(|item| item.path().contains(&menu)).unwrap();
            item.bounds().center()
        });
        cx.simulate_click(center, Modifiers::default());
        cx.run_until_parked();
        assert!(matches!(&choices.borrow()[..], [Current, Fresh, Fresh]));
    }
}
