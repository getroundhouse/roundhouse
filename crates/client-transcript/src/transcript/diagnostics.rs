use gpui_kit::component::v_flex;
use gpui_kit::{Context, Div, ParentElement as _, Styled as _, Window, div};
use protocol::client::window::Filter;

use super::Transcript;
use crate::diagnostics::{Timeline, bar};

impl Transcript {
    pub(super) fn window_filter(&self) -> Filter {
        if self.model.borrow().diagnostics.is_some() { Filter::Diagnostics } else { Filter::Conversation }
    }

    /// Local to this open chat. The list retains its row positions, including a
    /// scrolled reader's anchor and the live tail when following the conversation.
    pub fn toggle_diagnostics(&mut self, cx: &mut Context<Self>) {
        let showing = self.window_filter() == Filter::Diagnostics;
        self.model.borrow_mut().diagnostics = (!showing).then(|| Timeline::new(self.session.document(), &self.log));
        self.list.all_out_of_date();
        cx.notify();
    }

    pub(super) fn with_diagnostics(&self, chat: Div, window: &Window, cx: &Context<Self>) -> Div {
        if self.model.borrow().diagnostics.is_none() {
            return chat;
        }
        let this = cx.weak_entity();
        let controls = bar(
            move |cx| {
                let _ = this.update(cx, Self::toggle_diagnostics);
            },
            window,
            cx,
        );
        v_flex()
            .size_full()
            .child(crate::in_column(controls).flex_none().pt(look::Space::Small))
            .child(div().flex_1().min_h_0().child(chat))
    }
}
