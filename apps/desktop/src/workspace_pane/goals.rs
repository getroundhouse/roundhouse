use client_ui::goals::{Action, Effect};
use gpui_kit::{AnyElement, Context, Window};
use protocol::client::agent::SessionGoal;
use protocol::model::SessionId;

use super::{PaneEvent, WorkspacePane};

impl WorkspacePane {
    pub(super) fn goal_heading(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.active.as_ref()?;
        let bar = &self.chats.get(id)?.goal;
        let (id, this) = (id.clone(), cx.weak_entity());
        bar.heading(
            &self.composer.read(cx).value(),
            self.hub != super::composer::Hub::Away,
            move |action, window, cx| {
                let _ = this.update(cx, |pane, cx| {
                    if pane.active.as_ref() != Some(&id) {
                        return;
                    }
                    let effect = pane.held(&id).goal.act(action, window, cx);
                    if matches!(action, Action::Apply | Action::Cancel) && !matches!(effect, Effect::Error(_)) {
                        pane.focus_composer(window, cx);
                    }
                    pane.goal_effect(&id, effect, window, cx);
                });
            },
            window,
            cx,
        )
    }

    pub(super) fn submit_goal(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.active.clone() else { return false };
        let files = !self.attached.is_empty() || self.chats.get(&id).is_some_and(|c| c.restoring.is_some());
        let Some(effect) = self.held(&id).goal.submit(text, files) else { return false };
        self.goal_effect(&id, effect, window, cx);
        true
    }

    fn goal_effect(&mut self, id: &SessionId, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match effect {
            Effect::Nothing => {}
            Effect::KeepDraft => self.keep_typed(true, cx),
            Effect::Error(message) => cx.emit(PaneEvent::Error(message.into())),
            Effect::Empty => self.emptied_by_sending(window, cx),
            Effect::Ask(change) => {
                let id = id.clone();
                let text = self.composer.read(cx).text().to_string();
                let round = self.linked.round();
                let changing = self.linked.ask(SessionGoal { id: id.clone(), change });
                cx.spawn_in(window, async move |this, cx| {
                    let result = changing.recv().await;
                    let _ = this.update_in(cx, |pane, window, cx| {
                        let Some(chat) = pane.chats.get_mut(&id) else { return };
                        if chat.goal.answered(&result, round) {
                            if pane.active.as_ref() == Some(&id) {
                                if pane.composer.read(cx).value().as_str() == text {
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
