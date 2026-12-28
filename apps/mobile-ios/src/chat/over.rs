//! The chat keeps its last proposal or subagent while the workspace's changes are in front.

use client_core::records::{Snapshot, subagent_named};
use client_transcript::{ProposalEvent, ProposalView, Transcript, TranscriptEvent, shown_kind, subagent_standing};
use client_ui::LinkedProposal;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};
use protocol::model::{ProposalId, SessionId, SubagentId};

use super::view::{ChatEvent, ChatView, prose_lines, read};
use crate::chrome;

#[derive(Default)]
pub(super) struct Over {
    pub(super) front: Front,
    /// Keep the unsent answers and reading position when going back to chat or looking at changes.
    screen: Option<Screen>,
}

#[derive(Default, PartialEq, Eq)]
pub(super) enum Front {
    #[default]
    Chat,
    Changes,
    Linked,
}

enum Screen {
    Subagent(SubagentScreen),
    Proposal(ProposalScreen),
    Loading(LinkedProposal),
}

struct SubagentScreen {
    subagent: SubagentId,
    title: String,
    transcript: Entity<Transcript>,
    _events: Subscription,
}

struct ProposalScreen {
    view: Entity<ProposalView>,
    _answers: Subscription,
}

impl Over {
    pub(super) fn in_front(&self) -> bool {
        self.front != Front::Chat
    }

    pub(super) fn put_behind(&mut self) {
        if matches!(self.screen, Some(Screen::Loading(_))) {
            self.screen = None;
        }
        self.front = Front::Chat;
    }
}

impl ChatView {
    pub(crate) fn open_linked_proposal(&mut self, id: SessionId, proposal: LinkedProposal, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            self.pending_proposal = Some((id, proposal));
            return;
        };
        if shown.session.id != id {
            return;
        }
        if self.feed.snapshot().proposal(&id, &proposal.id).is_some() {
            self.open_proposal(&proposal.id, cx);
            return;
        }
        self.over.screen = Some(Screen::Loading(proposal));
        self.over.front = Front::Linked;
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn show_links(&self, visible: bool, cx: &mut Context<Self>) {
        let over = self.over.in_front() || self.read.behind_drawer;
        let linked = visible && self.over.front == Front::Linked;
        if self.links.set_shown(visible && !over) {
            cx.notify();
        }
        if let Some(shown) = &self.shown {
            shown.transcript.update(cx, |t, cx| t.set_shown(visible && !over, cx));
        }
        match self.over.screen.as_ref() {
            Some(Screen::Subagent(screen)) => screen.transcript.update(cx, |t, cx| t.set_shown(linked, cx)),
            Some(Screen::Proposal(screen)) => screen.view.update(cx, |v, cx| v.set_in_sight(linked, cx)),
            Some(Screen::Loading(_)) | None => {}
        }
    }

    pub(super) fn open_subagent(&mut self, subagent: SubagentId, title: String, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let records = self.feed.snapshot();
        // One named by the call that started it is named as its record names it, once that's come.
        let subagent =
            subagent_named(records.subagents(&shown.session.id), &subagent).map_or(subagent, |named| named.id.clone());
        let open = matches!(self.over.screen.as_ref(), Some(Screen::Subagent(screen)) if screen.subagent == subagent);
        if !open {
            let (hub, feed, session) = (self.hub.clone(), self.feed.clone(), shown.session.clone());
            let id = subagent.clone();
            let transcript = cx.new(|cx| {
                let mut transcript = Transcript::subagent(hub, &feed, &session, id, cx);
                transcript.records_changed(&records, cx);
                transcript
            });
            let events = cx.subscribe(&transcript, |chat, _, event: &TranscriptEvent, cx| match event {
                TranscriptEvent::Error(message) => chat.say(message, cx),
                TranscriptEvent::OpenSubagent { subagent, title } => {
                    chat.open_subagent(subagent.clone(), title.clone(), cx);
                }
                TranscriptEvent::OpenProposal { proposal } => chat.open_proposal(proposal, cx),
                TranscriptEvent::GoTo(target) => cx.emit(ChatEvent::GoTo(target.clone())),
                // Nothing is sent from it, it has no turns, approvals are the agent's, not the subagent's, and
                // nothing's found in it.
                TranscriptEvent::NotSent { .. }
                | TranscriptEvent::Resend(_)
                | TranscriptEvent::ViewChanged
                | TranscriptEvent::Answering { .. }
                | TranscriptEvent::TurnEnded
                | TranscriptEvent::Asking { .. }
                | TranscriptEvent::FindClosed => {}
            });
            self.over.screen = Some(Screen::Subagent(SubagentScreen { subagent, title, transcript, _events: events }));
        }
        self.over.front = Front::Linked;
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn open_proposal(&mut self, proposal: &ProposalId, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let open = matches!(self.over.screen.as_ref(), Some(Screen::Proposal(screen)) if screen.view.read(cx).proposal().id == *proposal);
        if !open {
            let Some(record) = self.feed.snapshot().proposal(&shown.session.id, proposal).cloned() else { return };
            let hub = self.hub.clone();
            let view = cx.new(|cx| ProposalView::new(record, hub, cx));
            view.read(cx).follow_records(self.feed.clone());
            let answers = cx.subscribe(&view, |chat, _, event: &ProposalEvent, cx| match event {
                ProposalEvent::Error(message) => chat.say(message, cx),
                ProposalEvent::GoTo(target) => {
                    cx.emit(ChatEvent::GoTo(target.clone()));
                }
            });
            self.over.screen = Some(Screen::Proposal(ProposalScreen { view, _answers: answers }));
        }
        self.over.front = Front::Linked;
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn over_records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        match self.over.screen.as_mut() {
            Some(Screen::Loading(proposal)) => {
                let id = proposal.id.clone();
                self.open_proposal(&id, cx);
            }
            Some(Screen::Subagent(screen)) => {
                // The hub follows one opened by the call that started it by the ID its agent gives it, once the agent
                // says it started.
                if let Some(named) = subagent_named(records.subagents(&session), &screen.subagent) {
                    screen.subagent = named.id.clone();
                }
                screen.transcript.update(cx, |transcript, cx| transcript.records_changed(records, cx));
            }
            Some(Screen::Proposal(screen)) => {
                let id = screen.view.read(cx).proposal().id.clone();
                if let Some(newer) = records.proposal(&session, &id) {
                    screen.view.update(cx, |view, cx| view.set_proposal(newer.clone(), cx));
                }
                screen.view.update(cx, |view, cx| view.records_changed(records, cx));
            }
            None => {}
        }
    }

    pub(super) fn over_screen(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let screen = match self.over.front {
            Front::Chat => return None,
            Front::Changes => return Some(self.changes.clone().into_any_element()),
            Front::Linked => self.over.screen.as_ref()?,
        };
        let back = chrome::back(cx, |chat, _, cx| {
            chat.over.put_behind();
            chat.showing_changed(cx);
            cx.notify();
        });
        let (title, under, body) = match screen {
            Screen::Loading(proposal) => (
                proposal.title.clone(),
                Some("Proposal".to_string()),
                look::nothing_to_show("Loading proposal…").into_any_element(),
            ),
            Screen::Subagent(screen) => {
                let records = self.feed.snapshot();
                let record =
                    self.session().and_then(|session| subagent_named(records.subagents(session), &screen.subagent));
                let title = record.and_then(|s| s.description.clone()).unwrap_or_else(|| screen.title.clone());
                let under = record.map(|s| match shown_kind(s.kind.as_deref()) {
                    Some(kind) => format!("{kind} · {}", subagent_standing(s)),
                    None => subagent_standing(s),
                });
                (title, under, read(&screen.transcript, window, cx))
            }
            Screen::Proposal(screen) => {
                let title = screen.view.read(cx).proposal().current.proposed.title.trim().to_string();
                let body = div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .line_height(prose_lines(window))
                    .child(screen.view.clone())
                    .into_any_element();
                (title, Some("Proposal".to_string()), body)
            }
        };
        let bottom = crate::safe_area::insets(window, cx).effective().bottom;
        let header = chrome::header(title.into(), under.map(SharedString::from), Some(&back), Vec::new(), window, cx);
        let screen = back
            .by_swiping(crate::safe_area::screen(window, cx))
            .pb(bottom)
            .child(header)
            .when_some(self.error.clone(), |d, error| d.child(chrome::error(error)))
            .child(body);
        Some(screen.into_any_element())
    }

    #[cfg(feature = "testing")]
    pub(crate) fn subagent_transcript(&self) -> Option<Entity<Transcript>> {
        match &self.over.screen {
            Some(Screen::Subagent(screen)) if self.over.front == Front::Linked => Some(screen.transcript.clone()),
            Some(_) | None => None,
        }
    }
}
