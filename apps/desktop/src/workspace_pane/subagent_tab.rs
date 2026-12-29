//! Opening another subagent shows that one in the same tab, so following subagents doesn't leave a trail of tabs. It
//! closes with its chat, since its agent stops then.

use std::sync::Arc;

use client_core::records::{Snapshot, subagent_named};
use client_transcript::{Transcript, TranscriptEvent, shown_kind, subagent_standing};
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled, Subscription, Window, div,
};
use look::{IconSizing as _, Typeset as _};
use protocol::model::{SessionId, Subagent, SubagentId};

use super::band::Band;
use super::{PaneEvent, Showing, WorkspacePane, tab};

#[derive(Default)]
pub(super) struct Subagents {
    tab: Option<SubagentTab>,
}

struct SubagentTab {
    session: SessionId,
    subagent: SubagentId,
    /// What its call says the subagent is for, shown until its record comes.
    title: String,
    transcript: Entity<Transcript>,
    /// Focused while the tab is in front, so the window's keys, such as `Ctrl-Tab`, still reach the pane.
    focus: FocusHandle,
    in_front: bool,
    _events: Subscription,
}

impl Subagents {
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

    pub(super) fn focus(&self) -> Option<&FocusHandle> {
        self.tab.as_ref().map(|tab| &tab.focus)
    }

    pub(super) fn transcript(&self) -> Option<&Entity<Transcript>> {
        self.tab.as_ref().map(|tab| &tab.transcript)
    }

    fn shown<'a>(&self, records: &'a Snapshot) -> Option<&'a Subagent> {
        let tab = self.tab.as_ref()?;
        records.subagent(&tab.session, &tab.subagent).map(AsRef::as_ref)
    }

    fn title(&self, records: &Snapshot) -> Option<String> {
        let tab = self.tab.as_ref()?;
        Some(self.shown(records).and_then(|s| s.description.clone()).unwrap_or_else(|| tab.title.clone()))
    }
}

impl WorkspacePane {
    pub fn subagent_tab(&self) -> Option<&SubagentId> {
        self.subagents.tab.as_ref().map(|tab| &tab.subagent)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn subagent_transcript(&self) -> Option<Entity<Transcript>> {
        self.subagents.tab.as_ref().map(|tab| tab.transcript.clone())
    }

    pub(super) fn every_transcript(&self) -> impl Iterator<Item = &Entity<Transcript>> {
        let tab = self.subagents.tab.as_ref().map(|tab| &tab.transcript);
        self.chats.values().filter_map(|chat| chat.transcript.as_ref()).map(|(transcript, _)| transcript).chain(tab)
    }

    pub(super) fn subagents_of(&self, session: &SessionId) -> &[Arc<Subagent>] {
        self.shown.all().subagents(session)
    }

    /// `title` is what its call says the subagent is for.
    pub fn open_subagent_tab(
        &mut self,
        session: SessionId,
        subagent: SubagentId,
        title: String,
        cx: &mut Context<Self>,
    ) {
        // One named by the call that started it is named as its record names it, once that's come.
        let subagent =
            subagent_named(self.subagents_of(&session), &subagent).map_or(subagent, |named| named.id.clone());
        let tab = self.subagents.tab.as_ref();
        let showing = tab.is_some_and(|tab| tab.session == session && tab.subagent == subagent);
        if !showing && let Some(chat) = self.shown.session(&session).cloned() {
            let (hub, records, shown) = (self.linked.clone(), self.shown.all().clone(), subagent.clone());
            let feed = self.records.clone();
            let links = Self::file_links(cx);
            let transcript = cx.new(|cx| {
                let mut transcript = Transcript::subagent(hub, &feed, &chat, shown, cx).with_file_links(links);
                transcript.set_thinking_open(crate::settings::get(cx).always_expand_thinking, cx);
                transcript.records_changed(&records, cx);
                transcript
            });
            let chat = session.clone();
            let events = cx.subscribe(&transcript, move |this, _, event: &TranscriptEvent, cx| match event {
                TranscriptEvent::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
                TranscriptEvent::OpenSubagent { subagent, title } => {
                    this.open_subagent_tab(chat.clone(), subagent.clone(), title.clone(), cx);
                }
                TranscriptEvent::OpenProposal { proposal } => this.open_proposal_tab(chat.clone(), proposal, true, cx),
                // Nothing is sent from it, and no question is asked in it, since approvals are the agent's, not the
                // subagent's.
                TranscriptEvent::GoTo(target) => cx.emit(PaneEvent::GoTo(target.clone())),
                TranscriptEvent::ViewChanged => cx.notify(),
                TranscriptEvent::NotSent { .. }
                | TranscriptEvent::Resend(_)
                | TranscriptEvent::Answering { .. }
                | TranscriptEvent::TurnEnded
                | TranscriptEvent::Asking { .. }
                | TranscriptEvent::FindClosed => {}
            });
            let focus = cx.focus_handle();
            self.subagents.tab =
                Some(SubagentTab { session, subagent, title, transcript, focus, in_front: false, _events: events });
        }
        self.bring_to_front(Showing::Subagent, cx);
    }

    pub fn close_subagent_tab(&mut self, cx: &mut Context<Self>) {
        if self.subagents.tab.take().is_some_and(|tab| tab.in_front) {
            self.bring_to_front(Showing::Chat, cx);
        }
        cx.notify();
    }

    pub(super) fn keep_subagent_tab_valid(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.subagents.tab_session() else { return };
        if !self.open_sessions().any(|s| &s.id == session) {
            self.close_subagent_tab(cx);
        }
    }

    /// A tab opened before its record came names it by the call that started it, and the hub follows it by the ID
    /// its agent gives it once it starts.
    pub(super) fn name_the_tab_s_subagent(&mut self) {
        if let Some(tab) = &mut self.subagents.tab
            && let Some(named) = subagent_named(self.shown.all().subagents(&tab.session), &tab.subagent)
        {
            tab.subagent = named.id.clone();
        }
    }

    /// The subagent tab, its title in italics, since it's replaced rather than added to.
    pub(super) fn subagent_tab_element(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = self.subagents.title(self.shown.all())?;
        let selected = self.showing() == Showing::Subagent;
        let close =
            tab::close_button("close-subagent-tab", "Close subagent tab", cx, |t, _, cx| t.close_subagent_tab(cx));
        let tab = look::tab("show-subagent-tab", title.clone(), look::TabWidth::Even)
            .label(format!("Subagent: {title}"))
            .tooltip(title)
            .mark(Icon::new(IconName::Bot).sized(look::IconSize::Large, window))
            .replaced()
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(|t, _, _, cx| t.bring_to_front(Showing::Subagent, cx)));
        let view = self.subagents.transcript()?.read(cx);
        Some(view.connection_tab(tab, selected, &self.chat_scroll, crate::sides::between(window, cx)))
    }

    pub(super) fn subagent_view(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(tab) = &self.subagents.tab else { return div().into_any_element() };
        v_flex()
            .track_focus(&tab.focus)
            .flex_1()
            .min_h_0()
            .w_full()
            .children(self.subagents.title(self.shown.all()).map(|title| {
                let chat = self.shown.session(&tab.session);
                let from = chat.map(|chat| (chat.id.clone(), chat.label().to_string()));
                band(from, title, self.subagents.shown(self.shown.all()), window, cx)
            }))
            .child(div().flex_1().min_h_0().w_full().child(Transcript::drawn(&tab.transcript, cx)))
            .into_any_element()
    }
}

fn band(
    from: Option<(SessionId, String)>,
    title: String,
    subagent: Option<&Subagent>,
    window: &Window,
    cx: &Context<WorkspacePane>,
) -> AnyElement {
    let colors = look::colors(cx);
    let after = subagent
        .and_then(|s| shown_kind(s.kind.as_deref()))
        .map(|kind| look::chip(look::ChipKind::Subagent, look::ChipSize::Regular, kind.to_string()).into_any_element());
    let end = subagent.map(subagent_standing).map(|standing| {
        div()
            .flex_none()
            .typeset(look::Type::Detail, window)
            .text_color(colors.text_faint)
            .child(standing)
            .into_any_element()
    });
    Band { id: "subagent", icon: Icon::new(IconName::Bot), from, title, after, end }.element(window, cx)
}
