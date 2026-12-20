//! The hub decides whether restarting needs the person's say, since only it knows whether the agent is at work, so this
//! asks them only once it's refused, as moving a chat to another account does.

use client_core::restarting::Restarting;
use gpui_kit::{Context, Window};
use protocol::client::sessions::SessionRestartAgent;
use protocol::model::{RunId, SessionId};

use super::{PaneEvent, WorkspacePane};
use crate::asking::{self, Question};

impl WorkspacePane {
    pub(super) fn restart_agent(
        &mut self,
        session: SessionId,
        run: RunId,
        why: Restarting,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restarting = self.linked.ask(SessionRestartAgent { id: session.clone(), run, force });
        cx.spawn_in(window, async move |this, cx| {
            let restarted = restarting.recv().await;
            let _ = this.update_in(cx, |_, _, cx| {
                let Err(e) = restarted else { return };
                if force || e.would_lose().is_none() {
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("restart the agent", &e)));
                    return;
                }
                let pane = cx.weak_entity();
                cx.emit(PaneEvent::Present(std::rc::Rc::new(move |window, cx| {
                    let (session, why) = (session.clone(), why.clone());
                    let _ = pane.update(cx, |t, cx| t.confirm_forced_restart(session, run, why, window, cx));
                })));
            });
        })
        .detach();
    }

    /// Says what it stops from the chat as this client has it, since the hub's refusal doesn't say.
    fn confirm_forced_restart(
        &mut self,
        session: SessionId,
        run: RunId,
        why: Restarting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(says) = self.shown.session(&session).map(|chat| why.stops(chat)) else { return };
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
            let (session, why) = (session.clone(), why.clone());
            let _ = this.update(cx, |t, cx| t.restart_agent(session, run, why, true, window, cx));
        });
    }
}
