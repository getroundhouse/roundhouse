//! The hub decides whether restarting needs the person's say, since only it knows whether the agent is at work, so this
//! asks them only once it's refused, as moving a chat to another account does.

use client_core::restarting::Restarting;
use gpui_kit::{Context, Window};
use protocol::client::chat_controls::RestartRefusal;
use protocol::model::{ChatId, RunId};

use super::{PaneEvent, WorkspacePane};
use crate::asking::{self, Question};

impl WorkspacePane {
    pub(super) fn restart_agent(
        &mut self,
        chat: ChatId,
        run: RunId,
        why: Restarting,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restarting = self
            .linked
            .send(|api: protocol::client::chat_controls::ChatControlsClient| api.restart(chat.clone(), run, force));
        cx.spawn_in(window, async move |this, cx| {
            let result = restarting.await;
            let _ = this.update_in(cx, |_, _, cx| {
                let message = match result {
                    Ok(Ok(())) => return,
                    Ok(Err(RestartRefusal::Interrupts { turn, background })) if !force => {
                        let pane = cx.weak_entity();
                        let says = why.stops(turn, background);
                        cx.emit(PaneEvent::Present(std::rc::Rc::new(move |window, cx| {
                            let _ = pane.update(cx, |_, cx| {
                                Self::ask_restart(chat.clone(), run, why.clone(), says.clone(), window, cx);
                            });
                        })));
                        return;
                    }
                    Ok(Err(RestartRefusal::Refused(reason))) => {
                        client_core::refusals::couldnt_because("restart the agent", &reason.to_string())
                    }
                    Ok(Err(RestartRefusal::Unknown | RestartRefusal::Interrupts { .. })) => {
                        client_core::refusals::couldnt_because("restart the agent", "the hub refused the restart")
                    }
                    Err(error) => client_core::refusals::couldnt_call("restart the agent", error),
                };
                cx.emit(PaneEvent::Error(message));
            });
        })
        .detach();
    }

    fn ask_restart(
        chat: ChatId,
        run: RunId,
        why: Restarting,
        says: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = Question {
            id: "restart-agent",
            title: "Restart the agent?".into(),
            says: says.into(),
            keep: "Keep working",
            act: "Restart",
            removes: false,
        };
        let this = cx.weak_entity();
        asking::ask(asked, window, cx, move |window, cx| {
            let (chat, why) = (chat.clone(), why.clone());
            let _ = this.update(cx, |t, cx| t.restart_agent(chat, run, why, true, window, cx));
        });
    }
}
