use gpui_kit::ParentElement as _;
use look::{Banner, BannerKind, ButtonKind, ControlSize};

pub fn chat_disconnected(waiting: bool, retry: Option<Box<dyn Fn()>>) -> Banner {
    let mut button = look::button("retry-chat", ButtonKind::Borderless, ControlSize::Small, "Retry").waiting(waiting);
    if let Some(retry) = retry {
        button = button.on_click(move |_, _, _| retry());
    }
    look::banner(BannerKind::Warning).child("This chat is disconnected.").answer(button)
}

impl super::Transcript {
    pub(super) fn with_connection_warning(&self, chat: gpui_kit::Div) -> gpui_kit::Div {
        use client_core::session_log::ChatRetry;
        use gpui_kit::component::v_flex;
        use gpui_kit::{Styled as _, div};

        let Some(retry) = self.log.retry() else { return chat };
        let session = self.session.clone();
        let warning = chat_disconnected(retry == ChatRetry::Reconnecting, Some(Box::new(move || session.retry())));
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
