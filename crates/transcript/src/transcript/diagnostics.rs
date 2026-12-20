use gpui_kit::component::v_flex;
use gpui_kit::{Context, Div, ParentElement as _, Styled as _, Window, div};

use super::Transcript;
use crate::diagnostics::{Timeline, bar};

impl Transcript {
    /// Local to this open chat. The list retains its row positions, including a
    /// scrolled reader's anchor and the live tail when following the conversation.
    pub fn toggle_diagnostics(&mut self, cx: &mut Context<Self>) {
        let showing = self.model.borrow().diagnostics.is_some();
        self.model.borrow_mut().diagnostics = (!showing).then(|| Timeline::new(&self.log, look::local_clock(cx)));
        self.list.all_out_of_date();
        self.find_again(cx);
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
