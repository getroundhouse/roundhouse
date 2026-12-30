use client_core::transcript_log::ChatRetry;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{Banner, BannerKind, ButtonKind, ControlSize, IconSize, IconSizing as _, Reach, Space, Type, Typeset as _};
use protocol::model::ChatId;

use super::Transcript;

pub fn chat_disconnected(waiting: bool, retry: Option<Box<dyn Fn()>>) -> Banner {
    let mut button = look::button("retry-chat", ButtonKind::Borderless, ControlSize::Small, "Retry").waiting(waiting);
    if let Some(retry) = retry {
        button = button.on_click(move |_, _, _| retry());
    }
    look::banner(BannerKind::Warning).child("This chat is disconnected.").answer(button)
}

fn triangle(window: &Window, cx: &App) -> Icon {
    Icon::new(IconName::TriangleAlert).sized(IconSize::Large, window).text_color(look::colors(cx).warning)
}

pub(crate) fn warning(open: bool, window: &Window, cx: &App) -> look::Button {
    look::glyph_button("chat-connection", ButtonKind::Borderless, ControlSize::Small, triangle(window, cx))
        .on(open)
        .accessibility_label("Chat disconnected")
        .tooltip("Chat disconnected")
}

pub(crate) fn retry(waiting: bool) -> look::Button {
    look::button("retry-chat", ButtonKind::Quiet, ControlSize::Small, "Retry").waiting(waiting)
}

pub(crate) fn card(button: look::Button, window: &Window, cx: &App) -> Div {
    let title = div().typeset(Type::Body, window).emphasis().child("Chat disconnected");
    let why = div()
        .typeset(Type::Body, window)
        .text_color(look::colors(cx).text_muted)
        .child("Retry to catch up. This won’t send your draft or restart the agent.");
    look::over(cx)
        .flex()
        .flex_col()
        .w_full()
        .p(Space::Medium)
        .gap(Space::Small)
        .child(title)
        .child(why)
        .child(h_flex().justify_end().child(button))
}

pub(crate) fn status(saved_prompt: bool, button: look::Button, window: &Window, cx: &App) -> Div {
    let message = "Couldn’t load chat";
    let label = div()
        .id("chat-load-error")
        .role(Role::Status)
        .aria_label(message)
        .typeset(Type::Body, window)
        .child(message)
        .test_support();
    let line = h_flex().gap(Space::Small).child(triangle(window, cx)).child(label).child(button);
    let detail = "Your first prompt was saved.";
    let saved = div()
        .id("first-prompt-saved")
        .role(Role::Status)
        .aria_label(detail)
        .pl(Space::XLarge)
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child(detail)
        .test_support();
    v_flex().gap(Space::XSmall).child(line).when(saved_prompt, |row| row.child(saved))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum RetrySite {
    Tab,
    EmptyChat,
}

impl Transcript {
    /// Only the transcript receiving the first prompt can confirm it, until the prompt itself arrives.
    pub fn first_prompt_saved(&mut self, first: &ChatId) {
        self.first_prompt_saved = self.chat_id() == first && !self.current_window() && !self.log.has_messages();
    }

    // Cache invalidation follows the chat even while a hub reconnect hides its warning.
    pub(super) fn retry_at(&self, site: RetrySite) -> Option<ChatRetry> {
        let retry = self.log.retry()?;
        let placement = if self.log.has_messages() { RetrySite::Tab } else { RetrySite::EmptyChat };
        (site == placement).then_some(retry)
    }

    fn retry_action(&self) -> Option<impl Fn() + 'static> {
        let reader = std::rc::Rc::downgrade(self.reader.active()?);
        Some(move || {
            if let Some(reader) = reader.upgrade() {
                reader.retry();
            }
        })
    }

    pub(super) fn retry_button(&self, site: RetrySite) -> Option<look::Button> {
        let state = self.retry_at(site).filter(|_| self.hub.caught_up())?;
        let retry_chat = self.retry_action()?;
        Some(retry(state == ChatRetry::Reconnecting).on_click(move |_, _, cx| {
            cx.stop_propagation();
            retry_chat();
        }))
    }

    pub(super) fn with_connection_warning(&self, chat: Div, window: &Window, cx: &App) -> Div {
        let warning = match Reach::of(window) {
            Reach::Handheld => {
                let Some(state) = self.log.retry() else { return chat };
                let Some(retry) = self.retry_action() else { return chat };
                chat_disconnected(state == ChatRetry::Reconnecting, Some(Box::new(retry))).into_any_element()
            }
            Reach::Desk => {
                let Some(button) = self.retry_button(RetrySite::EmptyChat) else { return chat };
                let row = status(self.first_prompt_saved, button, window, cx);
                crate::in_column(row.pt(client_ui::chat_column::top(window))).flex_none().into_any_element()
            }
        };
        v_flex().size_full().child(warning).child(div().flex_1().min_h_0().child(chat))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Context, IntoElement, Modifiers, Render, TestAppContext, Window};
    use look::Combination;

    struct Warning(Rc<Cell<usize>>);

    impl Render for Warning {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.0.clone();
            let retry = move || clicks.set(clicks.get() + 1);
            super::chat_disconnected(self.0.get() > 0, Some(Box::new(retry)))
        }
    }

    #[gpui_kit::test]
    fn retry_accepts_one_click_while_the_chat_reconnects(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(Combination::COMPUTER, cx));
        let clicks = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Warning(clicks.clone())
        });
        for _ in 0..2 {
            let center = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.find("retry-chat").bounds().center()
            });
            cx.simulate_click(center, Modifiers::default());
            cx.run_until_parked();
            assert_eq!(clicks.get(), 1);
        }
    }
}
