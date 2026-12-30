use std::collections::{HashMap, VecDeque};

use attaching::Composed;
use client_core::records::InWorkspace;
use client_core::tool_servers::ReloadRequest;
use client_core::{Drafts, Hub, RecordsFeed, Round};
use client_transcript::Transcript;
use client_ui::CommandHandle;
use client_ui::references::Links;
use conversation::Conversations;
use file_tab::FileTab;
use gpui_kit::{AnyWindowHandle, Context, Entity, SharedString, Subscription, Task, Window};
use protocol::attachment::Attachment;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::chats::ChatCreate;
use protocol::client::workspaces::WorkspaceDetail;
use protocol::model::{ChatId, Seq, TerminalId};
use reading::Reading;

use super::{OfHub, attaching, closed, composer, file_tab, proposal_tab, queue, reading, subagent_tab, terminals};
use crate::all_files::AllFiles;
use crate::attached::Attachments;
use crate::changes::Changes;
use crate::file_diff::FileDiff;
use crate::file_view::FileView;
use crate::review::{ComparisonPanel, Review};
use crate::sidebar_tabs::TabShown;
use crate::tool_sign_in::ToolSigningIn;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Showing {
    #[default]
    Chat,
    File,
    Subagent,
    Terminal,
    Proposal,
}

/// Made together the first time the sidebar of changes opens, then kept.
pub struct Diff {
    pub review: Entity<Review>,
    /// A file opened from Changes.
    pub file: Entity<FileDiff>,
    pub comments: Entity<crate::file_comments::Comments>,
    /// A file opened from All files.
    pub viewer: Entity<FileView>,
    pub(super) comparison: Entity<ComparisonPanel>,
    pub changes: Entity<Changes>,
    pub all_files: Entity<AllFiles>,
    pub(super) sidebar_tab: TabShown,
    /// Here so there's never a file tab without a view to show in it.
    pub(super) tab: Option<FileTab>,
    /// Where the tab goes once the file it shows can be left, as asked while what's typed in it is saved.
    pub(super) leaving_for: Option<file_tab::TabTo>,
    /// A turn ended while the pane wasn't on screen, so the files are listed again once it is.
    pub(super) files_behind: bool,
    pub(super) following: u64,
}

impl Diff {
    /// Ignore a late file or folder lookup once the person goes elsewhere or the worktree becomes unreadable,
    /// even if they come back before the reply arrives.
    pub(super) fn drop_pending_link(&mut self) {
        self.following += 1;
    }
}

/// What the pane holds for a chat, from the first time it holds anything until the chat closes, when it all goes at
/// once.
#[derive(Default)]
pub(super) struct Chat {
    /// The view keeps its place even when its reader has gone.
    pub(super) transcript: Option<(Entity<Transcript>, Subscription)>,
    /// Local edits and returned prompts can be saved once this chat has restored its first draft.
    pub(super) restored: bool,
    /// The chat's draft while it isn't showing. The composer holds the showing chat's.
    pub(super) draft: Option<Composed>,
    /// Those that haven't been read back yet.
    pub(super) restoring: Option<Vec<Attachment>>,
    pub(super) settings: client_core::chat_settings::Edits,
    /// The reply the chat is being marked read up to, while it is. It shows as read meanwhile, so a reply that comes
    /// while it's showing doesn't flash as unread first.
    pub(super) marking: Option<Seq>,
    pub(super) goal: client_ui::goals::Bar,
    pub(super) steps: client_ui::StepsTrayState,
}

/// Shown once client-core's copy of the records has it open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Next {
    Chat(ChatId, Option<client_ui::LinkedProposal>),
    Terminal(TerminalId),
}

pub struct WorkspacePane {
    pub(super) level_preview: Option<gpui_kit::Task<()>>,
    pub(super) model_picker: Option<gpui_kit::Entity<client_ui::model_selection::Picker>>,
    /// Followed over every connection.
    pub(super) linked: Hub,
    pub(crate) hub_machine: String,
    /// When the pane last carried on on a connection, so it knows when the next has caught up.
    pub(super) round: Round,
    /// The connection on which the hub couldn't locate sent files. The next hub may have been updated.
    pub(super) attachment_links_unsupported: Option<Round>,
    pub(super) records: RecordsFeed,
    pub(super) shown: InWorkspace,
    /// The chat or terminal to show next, only the last whose reply came, so one whose record comes after a newer
    /// one's doesn't take the front from it.
    pub(super) showing_next: Option<Next>,
    pub(super) reads: super::chat_reads::Reads,
    pub active: Option<ChatId>,
    pub(super) chat_scroll: gpui_kit::ScrollHandle,
    pub(super) chats: HashMap<ChatId, Chat>,
    pub(super) keeper: Drafts,
    pub(super) attached: Attachments,
    pub(super) waiting: Option<Composed>,
    /// Whether a chat is being made, so a workspace with none joins the one on its way rather than making a second.
    pub(super) creating_chat: bool,
    /// Oldest first. Each is made once the one before it is, so they open in the order they were asked for.
    pub(super) chats_asked_for: VecDeque<ChatCreate>,
    pub(super) queue_scroll: gpui_kit::ScrollHandle,
    pub(super) queue_edit: Option<queue::Editing>,
    /// Links drawn in the composer and the queue above it.
    pub(super) composer_links: Links<()>,
    pub(super) closed_menu: closed::Menu,
    pub(super) workspace_change: CommandHandle,
    pub(super) retitling: CommandHandle,
    pub(super) reading: Reading,
    pub(super) dictation_chat: Option<ChatId>,
    pub(super) talking: Option<super::talking::Talking>,
    pub(super) conversations: Entity<Conversations>,
    /// The view draws the window again as it changes.
    pub(super) tool_sign_in: Entity<ToolSigningIn>,
    pub(super) reload_request: ReloadRequest,
    /// Conversation mode being set up, while its card shows how dictation and speech stand. The mode starts once both
    /// are ready, unless the card has closed.
    pub(super) setting_up: Option<super::setting_up::SettingUp>,
    pub(super) after_dictation: dictation_ui::Pending<composer::Submission>,
    pub(super) composer: client_ui::MessageEditor,
    pub(super) start: Option<super::starting::Handoff>,
    pub(super) arrival: look::motion::Sliding,
    pub(super) start_error: Option<(ChatId, super::FirstIssue)>,
    pub diff: Option<Diff>,
    pub(super) subagents: subagent_tab::Subagents,
    pub(super) terminals: terminals::Terminals,
    pub(super) proposals: proposal_tab::Proposals,
    pub setup_log: Option<SharedString>,
    pub(super) setup_log_refresh: Option<Task<()>>,
    pub(super) cache_clock: Option<Task<()>>,
    pub(super) usage_clock: Option<(i64, Task<()>)>,
    /// Whether a new connection may have changed what the pane shows, until [`Self::catch_up`] reads it again.
    pub(super) behind: bool,
    pub(super) hub: composer::Hub,
    pub(super) window: AnyWindowHandle,
    pub(super) subscriptions: Vec<Subscription>,
}

impl WorkspacePane {
    pub(crate) fn new(
        of_hub: OfHub,
        shown: InWorkspace,
        retitling: &CommandHandle,
        requested: Option<(ChatId, Option<client_ui::LinkedProposal>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let OfHub { linked, records, conversations, tool_sign_in, machine, workspace_change } = of_hub;
        let composer = composer::new_input(None, window, cx);
        let composer_links = Links::for_editor(cx);
        composer_links.follow_records(records.clone());
        let mut this = Self {
            level_preview: None,
            model_picker: None,
            round: linked.round(),
            keeper: linked.drafts(),
            linked,
            hub_machine: machine,
            attachment_links_unsupported: None,
            records,
            shown,
            showing_next: None,
            active: None,
            reads: super::chat_reads::Reads::default(),
            chat_scroll: gpui_kit::ScrollHandle::new(),
            chats: HashMap::new(),
            attached: Attachments::default(),
            waiting: None,
            creating_chat: false,
            chats_asked_for: VecDeque::new(),
            queue_scroll: gpui_kit::ScrollHandle::new(),
            queue_edit: None,
            composer_links,
            closed_menu: closed::Menu::Shut,
            workspace_change: workspace_change.shared(cx),
            retitling: retitling.shared(cx),
            reading: Reading::default(),
            dictation_chat: None,
            talking: None,
            conversations,
            tool_sign_in,
            reload_request: ReloadRequest::Known,
            setting_up: None,
            after_dictation: dictation_ui::Pending::default(),
            composer,
            start: None,
            arrival: look::motion::Sliding::at(1.0),
            start_error: None,
            diff: None,
            subagents: subagent_tab::Subagents::default(),
            terminals: terminals::Terminals::default(),
            proposals: proposal_tab::Proposals::default(),
            setup_log: None,
            setup_log_refresh: None,
            cache_clock: None,
            usage_clock: None,
            behind: false,
            hub: composer::Hub::Here,
            window: window.window_handle(),
            subscriptions: Self::subscriptions(window, cx),
        };
        if let Some((id, proposal)) = requested {
            this.go_to_chat(id, proposal, cx);
        }
        this
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn composer(&self) -> &Entity<gpui_kit::component::input::TextareaState> {
        &self.composer.input
    }

    fn subscriptions(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let on_settings = Self::follow_settings(cx);
        let (on_dictation, on_release) =
            (crate::dictating::observe(cx, |_, cx| cx.notify()), cx.on_release(Self::let_go_unsaid));
        let [needs_dictation, needs_speech] = crate::conversing::observe_needs(window, cx, Self::start_once_ready);
        vec![on_settings, on_dictation, needs_dictation, needs_speech, on_release]
    }

    fn follow_settings(cx: &mut Context<Self>) -> Subscription {
        crate::settings::observe(cx, |this, cx| {
            cx.notify();
            for transcript in this.every_transcript() {
                transcript.update(cx, |t, cx| t.set_thinking_open(crate::settings::get(cx).always_expand_thinking, cx));
            }
        })
    }

    pub fn workspace(&self) -> &WorkspaceRow {
        self.shown.workspace()
    }

    pub(super) fn detail(&self) -> Option<&WorkspaceDetail> {
        self.shown.all().workspace_detail(&self.workspace().id)
    }

    pub(super) fn worktree(&self) -> Option<&str> {
        self.detail()?.path.as_deref()
    }

    pub fn transcript(&self) -> Option<Entity<Transcript>> {
        self.active.as_ref().and_then(|id| self.chats.get(id)?.transcript.as_ref()).map(|(view, _)| view.clone())
    }

    pub(super) fn held(&mut self, id: &ChatId) -> &mut Chat {
        self.chats.entry(id.clone()).or_default()
    }

    /// What's typed is sent again, the chat showing read, and a draft's files read back. What the hub reads from the
    /// worktree waits for [`Self::catch_up`], so a new connection doesn't start a worker for every pane at once.
    fn came_back(&mut self, cx: &mut Context<Self>) {
        self.hub = composer::Hub::Here;
        // The new hub's revisions can start below the last settings receipt.
        for chat in self.chats.values_mut() {
            chat.settings = client_core::chat_settings::Edits::default();
        }
        if self.attachment_links_unsupported.is_some_and(|last| last != self.round) {
            self.attachment_links_unsupported = None;
            self.refresh_chat_file_links(cx);
        }
        self.reload_request = ReloadRequest::Known;
        self.showing_changed(cx);
        self.bring_back_files(cx);
        self.behind = true;
    }

    pub fn catch_up(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.behind) {
            self.shown(cx);
        }
    }

    /// Reads again what the sidebar of changes and the file tab show of the worktree.
    pub fn shown(&mut self, cx: &mut Context<Self>) {
        self.behind = false;
        self.load_changes(cx);
    }

    /// Only what changed since the pane last looked is passed on.
    pub fn set_records(&mut self, shown: InWorkspace, cx: &mut Context<Self>) {
        let earlier = std::mem::replace(&mut self.shown, shown);
        let round = self.linked.round();
        let reconnected = std::mem::replace(&mut self.round, round) != round;
        if reconnected {
            self.came_back(cx);
        }
        let (id, now) = (self.workspace().id.clone(), self.shown.all().clone());
        let changes = now.changes_since(earlier.all());
        // Before the pane decides which chats and tabs stay.
        for transcript in self.every_transcript() {
            transcript.update(cx, |t, cx| t.records_changed(&now, cx));
        }
        if let Some(view) = self.proposals.view() {
            view.update(cx, |view, cx| view.records_changed(&now, cx));
        }
        self.composer_links.records_changed(&now, cx);
        if let Some(diff) = &self.diff {
            diff.comments.read(cx).links.clone().records_changed(&now, cx);
        }
        let received_detail = earlier.all().workspace_detail(&id).is_none() && self.detail().is_some();
        if self.drawn() && received_detail && self.diff.is_none() {
            self.load_changes(cx);
        }
        if self.workspace().status != earlier.workspace().status || self.workspace().setup != earlier.workspace().setup
        {
            self.tell_review_whether_readable(cx);
            self.file_tab_follows(cx);
            self.setup_changed(earlier.workspace().setup, cx);
        }
        if changes.workspace(&id) {
            self.take_drafts_from_elsewhere(cx);
        }
        self.name_the_tab_s_subagent();
        self.pass_on_proposals(&changes, cx);
        if now.terminals_loaded(&id) && changes.terminals(&id) {
            self.set_terminals(cx);
        }
        self.show_next(cx);
        self.sync_composer_state(&now);
        if let Some(diff) = &self.diff
            && (reconnected || changes.comparison(&id))
        {
            diff.comparison.update(cx, |panel, cx| panel.synchronize(&self.shown, cx));
        }
        if changes.workspace_changes(&id) {
            self.take_changed_files(cx);
        }
        if self.detail().is_some()
            && (received_detail || changes.comments(&id))
            && let Some(diff) = &self.diff
        {
            let comments = self.shown.comments().to_vec();
            diff.review.update(cx, |r, cx| r.set_comments(comments, cx));
        }
        cx.notify();
    }

    /// A click handler is already inside an update of the window, so `then` runs just after whatever called this.
    pub(super) fn with_window(
        &self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (handle, this) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| then(t, window, cx));
            });
        });
    }

    pub fn stop_agent(&mut self, cx: &mut Context<Self>) {
        if let Some(transcript) = self.transcript() {
            transcript.update(cx, Transcript::stop);
        }
    }
}
