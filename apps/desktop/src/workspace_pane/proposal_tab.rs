//! The tab opens by itself, without coming to the front, for a proposal the pane hasn't seen, so one waiting for the
//! person is a tab away without taking them from what they're doing. Its note is dictated into only while the tab is
//! in front, as `dictating` does for the composer.

use std::collections::HashSet;
use std::sync::Arc;

use client_core::hints::Around;
use client_core::records::Changes;
use client_transcript::{PROPOSAL_ICON, ProposalEvent, ProposalView};
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, IntoElement as _, ParentElement as _, Styled,
    Subscription, Window, div,
};
use look::{IconSizing as _, InRegion as _, Region};
use protocol::model::{Proposal, ProposalId, SessionId};

use super::band::Band;
use super::{PaneEvent, Showing, WorkspacePane, tab};

#[derive(Default)]
pub(super) struct Proposals {
    tab: Option<ProposalTab>,
    /// The proposals the pane has seen, so each opens the tab by itself only once.
    seen: HashSet<ProposalId>,
}

struct ProposalTab {
    session: SessionId,
    content: Content,
    in_front: bool,
}

enum Content {
    Loading(client_ui::LinkedProposal),
    Ready { view: Entity<ProposalView>, _answers: Subscription },
}

impl ProposalTab {
    fn title(&self, cx: &App) -> String {
        match &self.content {
            Content::Loading(proposal) => proposal.title.clone(),
            Content::Ready { view, .. } => view.read(cx).proposal().current.proposed.title.trim().to_string(),
        }
    }
}

impl Proposals {
    pub(super) fn in_front(&self) -> bool {
        self.tab.as_ref().is_some_and(|tab| tab.in_front)
    }

    pub(super) fn set_in_front(&mut self, in_front: bool) {
        if let Some(tab) = &mut self.tab {
            tab.in_front = in_front;
        }
    }

    pub(super) fn tab_session(&self) -> Option<&SessionId> {
        self.tab.as_ref().map(|tab| &tab.session)
    }

    pub(super) fn view(&self) -> Option<&Entity<ProposalView>> {
        match &self.tab.as_ref()?.content {
            Content::Loading(..) => None,
            Content::Ready { view, .. } => Some(view),
        }
    }

    /// Ends what its note was dictating, which a view that's gone can't do.
    fn take(&mut self, cx: &mut App) -> Option<ProposalTab> {
        let tab = self.tab.take()?;
        if let Content::Ready { view, .. } = &tab.content {
            view.update(cx, |view, cx| view.set_in_sight(false, cx));
        }
        Some(tab)
    }
}

impl WorkspacePane {
    /// A chip can name a proposal before the feed of its chat has caught up.
    pub(super) fn open_linked_proposal(
        &mut self,
        session: SessionId,
        proposal: client_ui::LinkedProposal,
        cx: &mut Context<Self>,
    ) {
        if self.shown.all().proposal(&session, &proposal.id).is_some() {
            self.open_proposal_tab(session, &proposal.id, true, cx);
            return;
        }
        self.proposals.take(cx);
        self.proposals.tab = Some(ProposalTab { session, content: Content::Loading(proposal), in_front: true });
        self.bring_to_front(Showing::Proposal, cx);
    }

    pub fn proposal_tab(&self, cx: &App) -> Option<ProposalId> {
        Some(self.proposals.view()?.read(cx).proposal().id.clone())
    }

    /// The pane takes records in after the feed has them, and decides then whether the tab shows it by itself.
    #[cfg(any(test, feature = "testing"))]
    pub fn has_proposal(&self, session: &SessionId, proposal: &ProposalId) -> bool {
        self.shown.all().proposal(session, proposal).is_some()
    }

    /// Until the pane has its record there's nothing to show, so the tab stays as it is, rather than coming to the
    /// front with another proposal in it.
    pub fn open_proposal_tab(
        &mut self,
        session: SessionId,
        proposal: &ProposalId,
        to_front: bool,
        cx: &mut Context<Self>,
    ) {
        let showing = self.proposal_tab(cx).as_ref() == Some(proposal);
        if !showing {
            let Some(record) = self.shown.all().proposal(&session, proposal).cloned() else { return };
            let in_front = self.proposals.in_front();
            let hub = self.linked.clone();
            let links = Self::file_links(cx);
            let view = cx.new(|cx| ProposalView::new(record, hub, cx).with_file_links(links));
            let pane = cx.weak_entity();
            let chat = session.clone();
            view.update(cx, |view, _| {
                view.set_dictation_hints(move |cx| {
                    pane.upgrade().map_or_else(Around::default, |pane| pane.read(cx).chat_around(&chat, cx))
                });
            });
            view.read(cx).follow_records(self.records.clone());
            let answers = cx.subscribe(&view, |_, _, event: &ProposalEvent, cx| match event {
                ProposalEvent::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
                ProposalEvent::GoTo(target) => {
                    cx.emit(PaneEvent::GoTo(target.clone()));
                }
            });
            self.proposals.take(cx);
            self.proposals.tab =
                Some(ProposalTab { session, content: Content::Ready { view, _answers: answers }, in_front });
        }
        if to_front {
            // Open on a line in the chat asks for the proposal as it is now, so a revision the tab held back shows.
            if let Some(view) = self.proposals.view() {
                view.update(cx, ProposalView::show_newest);
            }
            self.bring_to_front(Showing::Proposal, cx);
        }
        cx.notify();
    }

    pub fn close_proposal_tab(&mut self, cx: &mut Context<Self>) {
        if self.proposals.take(cx).is_some_and(|tab| tab.in_front) {
            self.bring_to_front(Showing::Chat, cx);
        }
        cx.notify();
    }

    pub(super) fn keep_proposal_tab_valid(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.proposals.tab_session() else { return };
        if !self.open_sessions().any(|s| &s.id == session) {
            self.close_proposal_tab(cx);
        }
    }

    /// Opens the tab by itself for the newest the pane hasn't seen.
    pub(super) fn pass_on_proposals(&mut self, changes: &Changes<'_>, cx: &mut Context<Self>) {
        let mut unseen: Option<Arc<Proposal>> = None;
        for (id, chat) in &self.chats {
            if chat.transcript.is_none() || !changes.proposals(id) {
                continue;
            }
            let list = self.shown.all().proposals(id);
            if let Some(view) = self.proposals.view() {
                let shown = view.read(cx).proposal().id.clone();
                if let Some(newer) = list.iter().find(|proposal| proposal.id == shown) {
                    view.update(cx, |view, cx| view.set_proposal(newer.clone(), cx));
                }
            }
            for proposal in list.iter().filter(|proposal| self.proposals.seen.insert(proposal.id.clone())) {
                unseen =
                    unseen.filter(|newest| newest.created_at_ms > proposal.created_at_ms).or(Some(proposal.clone()));
            }
        }
        if let Some(ProposalTab { session, content: Content::Loading(proposal), in_front }) = &self.proposals.tab {
            if changes.proposals(session) {
                self.open_proposal_tab(session.clone(), &proposal.id.clone(), *in_front, cx);
            }
            return;
        }
        // Not over what the person has chosen or written in the tab and not sent, which showing another would lose.
        let unsent = self.proposals.view().is_some_and(|view| view.read(cx).has_unsent(cx));
        if let Some(proposal) = unseen.filter(|_| !self.proposals.in_front() && !unsent) {
            self.open_proposal_tab(proposal.session_id.clone(), &proposal.id, false, cx);
        }
    }

    pub(super) fn proposal_tab_element(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = self.proposals.tab.as_ref()?.title(cx);
        let selected = self.showing() == Showing::Proposal;
        let close =
            tab::close_button("close-proposal-tab", "Close proposal tab", cx, |t, _, cx| t.close_proposal_tab(cx));
        let tab = look::tab("show-proposal-tab", title.clone(), look::TabWidth::Even)
            .label(format!("Proposal: {title}"))
            .tooltip(title)
            .mark(Icon::new(PROPOSAL_ICON).sized(look::IconSize::Large, window))
            .replaced()
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(|t, _, _, cx| t.bring_to_front(Showing::Proposal, cx)));
        Some(tab.into_any_element())
    }

    pub(super) fn proposal_view(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(tab) = &self.proposals.tab else { return div().into_any_element() };
        let body = match &tab.content {
            Content::Loading(..) => look::nothing_to_show("Loading proposal…").into_any_element(),
            Content::Ready { view, .. } => view.clone().into_any_element(),
        };
        let from = self.shown.session(&tab.session).map(|chat| (chat.id.clone(), chat.label().to_string()));
        v_flex()
            .region(Region::Proposal)
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                Band {
                    id: "proposal",
                    icon: Icon::new(PROPOSAL_ICON),
                    from,
                    title: tab.title(cx),
                    after: None,
                    end: None,
                }
                .element(window, cx),
            )
            .child(div().flex_1().min_h_0().w_full().child(body))
            .into_any_element()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn proposal_tab_view(&self) -> Option<Entity<ProposalView>> {
        self.proposals.view().cloned()
    }

    /// Focuses the proposal, so a copy and a select all come to it, and the window's keys still reach the pane.
    pub(super) fn focus_proposal(&self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        if let Some(view) = self.proposals.view() {
            window.focus(&view.focus_handle(cx), cx);
        }
    }
}
