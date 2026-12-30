use client_core::Approval;
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _};
use protocol::capability::approvals::Decision;
use protocol::client::chat_controls::{Answer, ChatControlsClient};
use protocol::client::reader::Body;
use protocol::model::{ApprovalId, SubagentId};

use super::{Model, Transcript, TranscriptEvent};
use crate::questions::{AroundRequest, Asks, QuestionPanel};

/// Where its record doesn't say what it's for, or hasn't come.
const A_SUBAGENT: &str = "Subagent";

impl Transcript {
    pub fn question(&self) -> Option<&Entity<QuestionPanel>> {
        self.asking.as_ref()
    }

    /// A request has its card while it's open, so its row changes height as it opens and closes.
    pub(super) fn follow_requests(&mut self, cx: &mut Context<Self>) {
        let open = self.log.open_requests();
        let mut model = self.model.borrow_mut();
        let now = open.iter().map(|item| item.order.id.seq).collect();
        for seq in model.open_requests.symmetric_difference(&now) {
            self.redraw(*seq, cx);
        }
        model.open_requests = now;
        if !self.read_only && model.alone.is_none() {
            model.servers.read(&open, cx);
        }
        if let Some(changed) = model.computers.read(&self.log, &open) {
            model.computers.notify(cx);
            self.redraw_rows(changed, cx);
        }

        // Only the oldest question takes the composer's place.
        let mut questions = open.into_iter().filter_map(|item| {
            let Body::ApprovalRequested { approval_id, asked_by, .. } = &item.body else { return None };
            let asks = Asks::of(&item.body, model.claims_of(item.run))?;
            Some((approval_id, asks, asked_by))
        });
        let oldest = questions.next();
        self.asked_after = questions.count();
        drop(model);
        let held = self.asking.as_ref().map(|panel| {
            let panel = panel.read(cx);
            (panel.approval_id(), panel.can_type())
        });
        if oldest.as_ref().map(|(id, asks, _)| (*id, asks.can_type(0))) != held {
            let left = self.asking.take().map(|panel| panel.focus_handle(cx));
            let this = cx.weak_entity();
            self.asking = oldest.map(|(id, asks, asked_by)| {
                cx.new(|cx| {
                    let panel = QuestionPanel::new(this, id.clone(), asks, asked_by.clone(), cx);
                    if let Some(records) = self.hub.records() {
                        panel.links.follow_records(records);
                    }
                    panel
                })
            });
            cx.emit(TranscriptEvent::Asking { left });
            cx.notify();
        }
        self.tell_the_panel(cx);
    }

    /// Each can change while the request waits, as a server is added, renamed or removed, a record comes or another
    /// agent asks.
    pub(super) fn tell_the_panel(&self, cx: &mut Context<Self>) {
        let Some(panel) = &self.asking else { return };
        let around = {
            let (panel, m) = (panel.read(cx), self.model.borrow());
            AroundRequest {
                server: panel.server().map(|server| m.tool_servers.shown(server).to_string()),
                asker: panel.asked_by().map(|subagent| m.subagent_called(subagent)),
                more_waiting: self.asked_after,
            }
        };
        panel.update(cx, |panel, cx| panel.set_around(around, cx));
    }

    pub(crate) fn answer_plan(&mut self, approval_id: ApprovalId, approve: bool, cx: &mut Context<Self>) {
        let decision = {
            let open = self.log.open_requests();
            let asked = open.iter().find(
                |item| matches!(&item.body, Body::ApprovalRequested { approval_id: id, .. } if *id == approval_id),
            );
            let Some(approval) = asked.and_then(|item| Approval::of_item(&item.body)) else { return };
            if approve { approval.approve() } else { Some(approval.refuse(None)) }
        };
        match decision {
            Some(decision) => self.answer_approval(approval_id, decision, cx),
            None => {
                cx.emit(TranscriptEvent::Error("Couldn't approve that: it asks for more than a yes".into()));
            }
        }
    }

    pub fn answer_approval(&mut self, approval_id: ApprovalId, decision: Decision, cx: &mut Context<Self>) {
        let id = self.chat_id.clone();
        if self.read_only {
            return;
        }
        let answering_id = approval_id.clone();
        let answering = self
            .hub
            .send(|api: ChatControlsClient| api.answer_approval(Answer { id, approval: approval_id, decision }));
        cx.spawn(async move |this, cx| {
            if let Err(e) = client_core::refusals::edited(answering.await) {
                let _ = this.update(cx, |t, cx| {
                    // The question is still waiting, so it can be answered again.
                    if let Some(panel) = t.asking.as_ref().filter(|p| *p.read(cx).approval_id() == answering_id) {
                        panel.update(cx, QuestionPanel::not_answered);
                    }
                    if let Some(card) = t.model.borrow().servers.answering(&answering_id) {
                        card.update(cx, |card, cx| card.set_sending(false, cx));
                    }
                    cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("answer that", &e)));
                });
            }
        })
        .detach();
    }
}

impl Model {
    pub(crate) fn subagent_called(&self, subagent: &SubagentId) -> String {
        self.subagents.called(subagent).unwrap_or_else(|| A_SUBAGENT.to_string())
    }
}
