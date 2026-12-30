use client_transcript::Transcript;
use client_ui::goals::Effect;
use gpui_kit::{AnyElement, Context, Window};
use protocol::client::chat_controls::ChatControlsClient;

use super::view::ChatView;

impl ChatView {
    pub(super) fn goal_heading(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.shown.as_ref()?;
        let (id, this) = (shown.chat.id.clone(), cx.weak_entity());
        Transcript::headings(
            &shown.transcript,
            &shown.goal,
            &self.composer.text(cx),
            self.hub.caught_up(),
            move |action, window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let Some(current) = view.shown.as_mut().filter(|s| s.chat.id == id) else { return };
                    let effect = current.goal.act(action);
                    view.goal_effect(effect, window, cx);
                });
            },
            window,
            cx,
        )
        .above
    }

    pub(super) fn submit_goal(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(shown) = &mut self.shown else { return false };
        let Some(effect) = shown.goal.submit(text, !self.kept.files.is_empty()) else {
            return false;
        };
        self.goal_effect(effect, window, cx);
        true
    }

    fn goal_effect(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match effect {
            Effect::Nothing => {}
            Effect::Empty => {
                if let Some(shown) = &self.shown {
                    shown.transcript.update(cx, Transcript::review_goal);
                }
                self.empty_goal(window, cx);
            }
            Effect::Error(message) => self.say(message, cx),
            Effect::Ask(change) => {
                let Some(id) = self.chat().cloned() else { return };
                let text = self.composer.text(cx);
                let round = self.hub.round();
                let changing = self.hub.send(|api: ChatControlsClient| api.change_goal(id.clone(), change));
                cx.spawn_in(window, async move |this, cx| {
                    let result = client_core::refusals::edited(changing.await);
                    let _ = this.update_in(cx, |view, window, cx| {
                        let Some(shown) = view.shown.as_mut().filter(|s| s.chat.id == id) else { return };
                        if shown.goal.answered(&result, round) && view.composer.text(cx) == text {
                            view.empty_goal(window, cx);
                        }
                        if let Err(e) = result {
                            view.say(&client_core::refusals::couldnt("change the goal", &e), cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn empty_goal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.composer.clear(window, cx);
        self.keep_typed(true, cx);
    }
}
