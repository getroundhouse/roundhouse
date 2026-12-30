use client_transcript::Transcript;
use client_ui::goals::Effect;
use gpui_kit::{Context, Window};
use protocol::client::chat_controls::ChatControlsClient;
use protocol::model::ChatId;

use super::{PaneEvent, WorkspacePane};

impl WorkspacePane {
    pub(super) fn goal_heading(&self, window: &Window, cx: &mut Context<Self>) -> Option<client_transcript::Headings> {
        let id = self.active.as_ref()?;
        let bar = &self.chats.get(id)?.goal;
        let (id, this) = (id.clone(), cx.weak_entity());
        Some(Transcript::headings(
            &self.transcript()?,
            bar,
            &self.composer.input.read(cx).value(),
            self.hub != super::composer::Hub::Away,
            move |action, window, cx| {
                let _ = this.update(cx, |pane, cx| {
                    if pane.active.as_ref() != Some(&id) {
                        return;
                    }
                    let effect = pane.held(&id).goal.act(action);
                    pane.goal_effect(&id, effect, window, cx);
                });
            },
            window,
            cx,
        ))
    }

    pub(super) fn submit_goal(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.active.clone() else { return false };
        let files = !self.attached.is_empty() || self.chats.get(&id).is_some_and(|c| c.restoring.is_some());
        let Some(effect) = self.held(&id).goal.submit(text, files) else { return false };
        self.goal_effect(&id, effect, window, cx);
        true
    }

    fn goal_effect(&mut self, id: &ChatId, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match effect {
            Effect::Nothing => {}
            Effect::Error(message) => cx.emit(PaneEvent::Error(message.into())),
            Effect::Empty => {
                if let Some(chat) = self.transcript() {
                    chat.update(cx, Transcript::review_goal);
                }
                self.emptied_by_sending(window, cx);
            }
            Effect::Ask(change) => {
                let id = id.clone();
                let text = self.composer.text(cx);
                let round = self.linked.round();
                let changing = self.linked.send(|api: ChatControlsClient| api.change_goal(id.clone(), change));
                cx.spawn_in(window, async move |this, cx| {
                    let result = client_core::refusals::edited(changing.await);
                    let _ = this.update_in(cx, |pane, window, cx| {
                        let Some(chat) = pane.chats.get_mut(&id) else { return };
                        if chat.goal.answered(&result, round) {
                            if pane.active.as_ref() == Some(&id) {
                                if pane.composer.input.read(cx).value().as_str() == text {
                                    pane.emptied_by_sending(window, cx);
                                }
                            } else if let Some(draft) = &mut chat.draft
                                && draft.text == text
                            {
                                draft.text.clear();
                                pane.keep_draft(&id, cx);
                            }
                        }
                        if let Err(error) = result {
                            cx.emit(PaneEvent::Error(client_core::refusals::couldnt("change the goal", &error)));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}
