use client_ui::goals::{Action, Effect};
use gpui_kit::{AnyElement, Context, Focusable as _, Window};
use protocol::client::agent::SessionGoal;

use super::view::ChatView;

impl ChatView {
    pub(super) fn goal_heading(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.shown.as_ref()?;
        let (id, this) = (shown.session.id.clone(), cx.weak_entity());
        shown.goal.heading(
            &self.composer.read(cx).value(),
            self.hub.caught_up(),
            move |action, window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let Some(current) = view.shown.as_mut().filter(|s| s.session.id == id) else { return };
                    let effect = current.goal.act(action, window, cx);
                    if matches!(action, Action::Cancel | Action::Apply) && !matches!(effect, Effect::Error(_)) {
                        view.composer.focus_handle(cx).focus(window, cx);
                    }
                    view.goal_effect(effect, window, cx);
                });
            },
            window,
            cx,
        )
    }

    pub(super) fn submit_goal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(shown) = &mut self.shown else { return false };
        let Some(effect) = shown.goal.submit(&self.composer.read(cx).value(), !shown.session.draft.files.is_empty())
        else {
            return false;
        };
        self.goal_effect(effect, window, cx);
        true
    }

    fn goal_effect(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match effect {
            Effect::Nothing => {}
            Effect::KeepDraft => self.keep_typed(true, cx),
            Effect::Empty => self.empty_goal(window, cx),
            Effect::Error(message) => self.say(message, cx),
            Effect::Ask(change) => {
                let Some(id) = self.session().cloned() else { return };
                let text = self.composer.read(cx).value();
                let round = self.hub.round();
                let changing = self.hub.ask(SessionGoal { id: id.clone(), change });
                cx.spawn_in(window, async move |this, cx| {
                    let result = changing.recv().await;
                    let _ = this.update_in(cx, |view, window, cx| {
                        let Some(shown) = view.shown.as_mut().filter(|s| s.session.id == id) else { return };
                        if shown.goal.answered(&result, round) && view.composer.read(cx).value() == text {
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
        self.composer.update(cx, |c, cx| c.set_value("", window, cx));
        self.keep_typed(true, cx);
    }
}
