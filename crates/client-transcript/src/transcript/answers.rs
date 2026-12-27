use client_core::Approval;
use client_core::session_log::RecordedApprovals;
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _};
use protocol::capability::approvals::Decision;
use protocol::client::agent::SessionDecide;
use protocol::client::reader::Body;
use protocol::model::{ApprovalId, Seq, Session, SubagentId};

use super::{Model, Transcript, TranscriptEvent};
use crate::questions::{AroundRequest, Asks, QuestionPanel};

struct Waiting {
    seq: Seq,
    approval_id: ApprovalId,
    asks: Asks,
    asked_by: Option<SubagentId>,
}

/// Where its record doesn't say what it's for, or hasn't come.
const A_SUBAGENT: &str = "Subagent";

impl Transcript {
    pub fn question(&self) -> Option<&Entity<QuestionPanel>> {
        self.asking.as_ref()
    }

    /// A plan's card whose approval opens or closes with it changes height, and so may what's asked in the composer's
    /// place.
    pub(super) fn follow_approvals(&mut self, session: &Session, cx: &mut Context<Self>) {
        let recorded = RecordedApprovals::of(session);
        if self.model.borrow().approvals == recorded {
            return;
        }
        let open = |transcript: &Self| -> Vec<Seq> {
            let m = transcript.model.borrow();
            transcript.log.open_approvals(&m.approvals).iter().map(|item| item.order.id.seq).collect()
        };
        let before = open(self);
        self.session.waiting_on(&recorded);
        self.model.borrow_mut().approvals = recorded;
        let after = open(self);
        if before == after {
            return;
        }
        let changed: Vec<Seq> =
            before.iter().chain(&after).copied().filter(|seq| before.contains(seq) != after.contains(seq)).collect();
        for seq in changed {
            self.remeasure(seq, cx);
        }
        self.follow_question(cx);
        self.follow_computer_requests(cx);
    }

    /// The transcript draws a question only once it's no longer waiting, so each row a question leaves changes height.
    /// A plan isn't asked here: its card is in the transcript.
    pub(super) fn follow_question(&mut self, cx: &mut Context<Self>) {
        let waiting = self.waiting_to_be_asked();
        let answered: Vec<Seq> =
            self.waiting.iter().copied().filter(|seq| !waiting.iter().any(|still| still.seq == *seq)).collect();
        self.waiting = waiting.iter().map(|waiting| waiting.seq).collect();
        for seq in answered {
            self.remeasure(seq, cx);
        }
        let oldest = waiting.into_iter().next();
        let held = self.asking.as_ref().map(|panel| (panel.read(cx).approval_id().clone(), panel.read(cx).can_type()));
        if oldest.as_ref().map(|oldest| (oldest.approval_id.clone(), oldest.asks.can_type(0))) != held {
            let left = self.asking.take().map(|panel| panel.focus_handle(cx));
            let this = cx.weak_entity();
            self.asking = oldest.map(|Waiting { approval_id, asks, asked_by, .. }| {
                cx.new(|cx| {
                    let panel = QuestionPanel::new(this, approval_id, asks, asked_by, cx);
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
                more_waiting: self.waiting.len().saturating_sub(1),
            }
        };
        panel.update(cx, |panel, cx| panel.set_around(around, cx));
    }

    /// Oldest first. Plans and image requests have controls in the transcript.
    fn waiting_to_be_asked(&self) -> Vec<Waiting> {
        let m = self.model.borrow();
        self.log
            .open_approvals(&m.approvals)
            .into_iter()
            .filter_map(|item| {
                let Body::ApprovalRequested { approval_id, asked_by, .. } = &item.body else { return None };
                Some(Waiting {
                    seq: item.order.id.seq,
                    approval_id: approval_id.clone(),
                    asks: Asks::of(&item.body, m.claims_of(item.run))?,
                    asked_by: asked_by.clone(),
                })
            })
            .collect()
    }

    pub(crate) fn answer_plan(&mut self, approval_id: ApprovalId, approve: bool, cx: &mut Context<Self>) {
        let decision = {
            let m = self.model.borrow();
            let open = self.log.open_approvals(&m.approvals);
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
        let id = self.session_id.clone();
        if self.read_only {
            return;
        }
        let answering_id = approval_id.clone();
        let answering = self.hub.ask(SessionDecide { id, approval_id, decision });
        cx.spawn(async move |this, cx| {
            if let Err(e) = answering.recv().await {
                let _ = this.update(cx, |t, cx| {
                    // The question is still waiting, so it can be answered again.
                    if let Some(panel) = t.asking.as_ref().filter(|p| *p.read(cx).approval_id() == answering_id) {
                        panel.update(cx, QuestionPanel::not_answered);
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
