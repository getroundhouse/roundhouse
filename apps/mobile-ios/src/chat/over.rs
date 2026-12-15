//! Opening a screen over the chat replaces the one open, so following subagents leaves no trail to go back through.

use client_core::records::{Snapshot, subagent_named};
use client_ui::LinkedProposal;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};
use protocol::model::{ProposalId, SessionId, SubagentId};
use transcript::{ProposalEvent, ProposalView, Transcript, TranscriptEvent, shown_kind, subagent_standing};

use super::view::{ChatEvent, ChatView, prose_lines, read};
use crate::chrome;

#[derive(Default)]
pub(super) enum Over {
    #[default]
    Nothing,
    InFront(Screen),
    /// Kept behind the chat after going back to it, so it's as it was if it's opened again.
    Behind(Screen),
}

pub(super) enum Screen {
    Subagent(SubagentScreen),
    Proposal(ProposalScreen),
    Loading(LinkedProposal),
}

pub(super) struct SubagentScreen {
    subagent: SubagentId,
    title: String,
    transcript: Entity<Transcript>,
    _events: Subscription,
}

pub(super) struct ProposalScreen {
    view: Entity<ProposalView>,
    _answers: Subscription,
}

impl Over {
    pub(super) fn in_front(&self) -> bool {
        matches!(self, Over::InFront(_))
    }

    fn screen(&self) -> Option<&Screen> {
        match self {
            Over::InFront(screen) | Over::Behind(screen) => Some(screen),
            Over::Nothing => None,
        }
    }

    fn screen_mut(&mut self) -> Option<&mut Screen> {
        match self {
            Over::InFront(screen) | Over::Behind(screen) => Some(screen),
            Over::Nothing => None,
        }
    }

    fn bring_in_front(&mut self) {
        *self = match std::mem::take(self) {
            Over::InFront(screen) | Over::Behind(screen) => Over::InFront(screen),
            Over::Nothing => Over::Nothing,
        };
    }

    fn put_behind(&mut self) {
        *self = match std::mem::take(self) {
            Over::Nothing | Over::InFront(Screen::Loading(_)) => Over::Nothing,
            Over::InFront(screen) | Over::Behind(screen) => Over::Behind(screen),
        };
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
        self.over = Over::InFront(Screen::Loading(proposal));
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn show_links(&self, visible: bool, cx: &mut Context<Self>) {
        let over = self.over.in_front();
        if self.links.set_shown(visible && !over) {
            cx.notify();
        }
        if let Some(shown) = &self.shown {
            shown.transcript.update(cx, |t, cx| t.set_shown(visible && !over, cx));
        }
        match self.over.screen() {
            Some(Screen::Subagent(screen)) => screen.transcript.update(cx, |t, cx| t.set_shown(visible && over, cx)),
            Some(Screen::Proposal(screen)) => screen.view.update(cx, |v, cx| v.set_in_sight(visible && over, cx)),
            Some(Screen::Loading(_)) | None => {}
        }
    }

    pub(super) fn open_subagent(&mut self, subagent: SubagentId, title: String, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let records = self.feed.snapshot();
        // One named by the call that started it is named as its record names it, once that's come.
        let subagent =
            subagent_named(records.subagents(&shown.session.id), &subagent).map_or(subagent, |named| named.id.clone());
        let open = matches!(self.over.screen(), Some(Screen::Subagent(screen)) if screen.subagent == subagent);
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
                | TranscriptEvent::Answering { .. }
                | TranscriptEvent::TurnEnded
                | TranscriptEvent::Asking { .. }
                | TranscriptEvent::FindClosed => {}
            });
            self.over = Over::Behind(Screen::Subagent(SubagentScreen { subagent, title, transcript, _events: events }));
        }
        self.over.bring_in_front();
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn open_proposal(&mut self, proposal: &ProposalId, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let open = matches!(self.over.screen(), Some(Screen::Proposal(screen)) if screen.view.read(cx).proposal().id == *proposal);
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
            self.over = Over::Behind(Screen::Proposal(ProposalScreen { view, _answers: answers }));
        }
        self.over.bring_in_front();
        self.showing_changed(cx);
        cx.notify();
    }

    pub(super) fn over_records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        match self.over.screen_mut() {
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
        let Over::InFront(screen) = &self.over else { return None };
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
            .by_swiping(v_flex().size_full())
            .pb(bottom)
            .child(header)
            .when_some(self.error.clone(), |d, error| d.child(chrome::error(error)))
            .child(body);
        Some(screen.into_any_element())
    }

    #[cfg(feature = "testing")]
    pub(crate) fn subagent_transcript(&self) -> Option<Entity<Transcript>> {
        match &self.over {
            Over::InFront(Screen::Subagent(screen)) => Some(screen.transcript.clone()),
            Over::InFront(Screen::Proposal(_) | Screen::Loading(_)) | Over::Behind(_) | Over::Nothing => None,
        }
    }
}
