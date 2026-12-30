use std::collections::HashMap;

use client_core::link::Link;
use client_core::records::Snapshot;
use client_core::{Hub, RecordsFeed};
use client_ui::{CommandHandle, SubscriptionHandle};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, FocusHandle, ScrollHandle, Task, WeakEntity, Window,
};
use hub_source::HubSource;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::projects::ProjectsClient;
use protocol::client::sidebar::SidebarClient;
use protocol::client::updates::HubUpdatesClient;
use protocol::model::{ChatId, WorkspaceId};
use quitting::Quitting;
use restarts::UpdateQuestion;

use super::failure::{ConnectionFailure, StoppedHub};
use super::selection::Selection;
use super::{home, hub_source, menu_button, notifying, quitting, restarts, settings};
use crate::checkout::Checkout;
use crate::new_workspace::NewWorkspacePane;
use crate::tool_sign_in::ToolSigningIn;
use crate::workspace_pane::WorkspacePane;

#[cfg(any(test, feature = "testing"))]
pub const SOUNDS_APART: std::time::Duration = notifying::SOUNDS_APART;

/// `at` has to be in the list, and `by` no bigger than the list.
pub(crate) fn wrapped_step(at: usize, by: isize, len: usize) -> usize {
    (at + len).wrapping_add_signed(by) % len
}

pub enum Linking {
    Connecting,
    /// Caught up on the hub's records.
    Ready,
    Failed(ConnectionFailure),
    /// The app starts no hub in its place until someone starts it.
    Stopped(StoppedHub),
}

impl Linking {
    pub(super) fn keeps_page(&self) -> bool {
        matches!(self, Self::Ready | Self::Connecting | Self::Failed(ConnectionFailure::Unreachable) | Self::Stopped(_))
    }
}

pub struct AppView {
    pub(crate) hub: HubSource,
    pub(super) visible: bool,
    pub(super) presentation: super::presentation::Pending,
    pub(crate) checkout: Option<Checkout>,
    pub(super) link: Link<HubSource>,
    /// Kept over every connection.
    pub(super) linked: Hub,
    pub(crate) project_names: Option<SubscriptionHandle<protocol::client::projects::ProjectList>>,
    /// Shows in each pane a draft made elsewhere once one typed here has reached the hub.
    pub(super) following_drafts: Option<Task<()>>,
    /// Set by [`Self::set_linking`], so the panes are told, and by `link_changed` once a new connection is ready.
    pub(super) linking: Linking,
    pub(super) progress: super::progress::Progress,
    /// As of when the panes were last told whether they're drawn.
    pub(super) in_front: bool,
    pub(super) conversations: Entity<conversation::Conversations>,
    pub(super) local_start: Option<protocol::client::HubStart>,
    pub(super) restarting_pid: Option<u32>,
    /// As of client-core's last change to them.
    pub(super) records: Snapshot,
    _background: Vec<Task<()>>,
    pub(super) selection: Selection,
    /// Whether the selected workspace shows, or Home in its place.
    pub(super) main: home::Main,
    /// Kept while it's put away.
    pub(crate) home: crate::home::Home,
    pub panes: HashMap<WorkspaceId, Entity<WorkspacePane>>,
    pub(super) notices: super::toasts::Notices,
    pub(super) archive_failures: super::archive_failures::Failures,
    /// The list is made again each frame, so it can't keep that itself.
    pub(crate) sidebar_scroll: ScrollHandle,
    pub(crate) sidebar: crate::sidebar::Kept,
    pub(crate) sidebar_data: SubscriptionHandle<protocol::client::sidebar::Sections>,
    /// Making, archiving or restoring a workspace. None can start while another is under way, so a button or key
    /// pressed twice does it once.
    pub(super) workspace_change: CommandHandle,
    pub(super) opening: super::workspaces::Opening,
    pub(crate) retitling: HashMap<WorkspaceId, CommandHandle>,
    /// Made the first time it opens, then kept with whatever was left in it.
    pub new_workspace: Option<Entity<NewWorkspacePane>>,
    pub(crate) starting: Option<super::workspaces::Starting>,
    pub(super) palette: Option<WeakEntity<super::palette::Palette>>,
    /// The Add Project dialog while it's open, so it's told of the records as they change.
    pub(super) add_project: Option<WeakEntity<super::add_project::Adding>>,
    /// Its pane is focused once the dialog or Settings closes.
    pub(super) focus_once_closed: Option<WorkspaceId>,
    /// No control took the press, so moving the mouse moves the window.
    pub(super) moving_window: bool,
    /// Whether a left press has had no release, for the release the system can keep.
    pub(super) unreleased: crate::lost_release::Unreleased,
    pub(super) focus: FocusHandle,
    pub(super) settings: settings::WindowSettings,
    pub(super) settings_focus: FocusHandle,
    /// Goes on whatever the window shows.
    pub(super) tool_sign_in: Entity<ToolSigningIn>,
    pub(super) window: AnyWindowHandle,
    /// Held so it stops when the view goes away.
    pub(super) following: Option<Task<()>>,
    pub update_question: Option<UpdateQuestion>,
    pub(super) updates: SubscriptionHandle<protocol::client::updates::UpdateStatus>,
    pub(super) hub_update_asked: Option<super::updating_hub::HubUpdateAsk>,
    pub quitting: Quitting,
    pub(super) restart_delay: Option<Task<()>>,
    /// Reading the older hub's status, so pressing again doesn't read it twice.
    pub(super) asking: Option<Task<()>>,
    pub(super) shown: Option<super::pull_requests::Shown>,
    pub(super) cache_clock: Option<Task<()>>,
    /// Off the Mac, while they're open from the button in the corner.
    pub(super) menus_open: Option<menu_button::OpenMenus>,
    pub(super) menus_say: Option<crate::menus::Says>,
    pub(super) telling: notifying::Telling,
    /// A chat to show once its workspace's pane is made, so the pane shows it from the start rather than reading
    /// another first.
    pub(super) chat_to_show: Option<(WorkspaceId, ChatId, Option<client_ui::LinkedProposal>)>,
    pub(super) archived: Option<super::archived::History>,
    pub(super) jump: Option<super::archived::Jump>,
    /// Starting the hub's service, until its hub listens, so Start can't be pressed twice.
    pub(super) starting_service: Option<Task<()>>,
}

impl AppView {
    fn follow_hub(hub: &Hub, local: bool, cx: &mut Context<Self>) -> Vec<Task<()>> {
        let mut tasks = vec![Self::follow_conversations(hub, cx), Self::follow_needs(hub, cx)];
        if local {
            tasks.push(Self::follow_workers(hub, cx));
        }
        tasks
    }

    fn observe_window(window: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        let focus = cx.focus_handle();
        Self::observe_the_app(cx);
        Self::observe_activation(window, cx);
        cx.on_focus_out(&focus, window, |view, event, window, cx| {
            // A field can keep focus after it disappears. A new field can have focus before its first frame.
            if window.focused(cx).is_some_and(|now| now == event.blurred && !now.is_rendered(window)) {
                view.focus_what_shows(window, cx);
            }
        })
        .detach();
        quitting::ask_first(window, cx);
        focus
    }

    pub(super) fn new(
        mut hub: HubSource,
        checkout: Option<Checkout>,
        settings: settings::WindowSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (link, linked, following) = Self::start_link(&mut hub, cx);
        Self {
            progress: super::progress::Progress::start(&hub, cx),
            focus: Self::observe_window(window, cx),
            _background: Self::follow_hub(&linked, hub.remote.is_none(), cx),
            hub,
            conversations: crate::conversing::conversations(linked.clone(), cx),
            project_names: None,
            sidebar_data: SubscriptionHandle::new(linked.client::<SidebarClient>().current(), cx),
            updates: SubscriptionHandle::new(linked.client::<HubUpdatesClient>().current(), cx),
            linked,
            following_drafts: None,
            link,
            visible: false,
            presentation: Vec::new(),
            checkout,
            linking: Linking::Connecting,
            in_front: false,
            local_start: None,
            restarting_pid: None,
            records: Snapshot::default(),
            selection: Selection::default(),
            main: home::Main::default(),
            home: crate::home::Home::new(window, cx),
            panes: HashMap::new(),
            notices: super::toasts::Notices::default(),
            archive_failures: super::archive_failures::Failures::default(),
            sidebar_scroll: ScrollHandle::new(),
            sidebar: crate::sidebar::Kept::default(),
            workspace_change: CommandHandle::new(cx),
            opening: super::workspaces::Opening::default(),
            retitling: HashMap::new(),
            new_workspace: None,
            starting: None,
            palette: None,
            add_project: None,
            focus_once_closed: None,
            moving_window: false,
            unreleased: crate::lost_release::Unreleased::default(),
            settings,
            settings_focus: cx.focus_handle(),
            tool_sign_in: Self::tool_sign_in(cx),
            window: window.window_handle(),
            following: Some(following),
            update_question: None,
            hub_update_asked: None,
            quitting: Quitting::No,
            restart_delay: None,
            asking: None,
            shown: None,
            cache_clock: None,
            menus_open: None,
            menus_say: None,
            telling: notifying::Telling::default(),
            chat_to_show: None,
            archived: None,
            jump: None,
            starting_service: None,
        }
    }

    pub(super) fn follow_projects(&mut self, cx: &mut Context<Self>) {
        if self.project_names.is_some() {
            return;
        }
        let names = SubscriptionHandle::new(self.linked.client::<ProjectsClient>().summaries(), cx);
        // An older hub already supplies the names in its records. Try again on the next connection.
        if names.current().is_err() {
            return;
        }
        self.project_names = Some(names);
    }

    fn tool_sign_in(cx: &mut Context<Self>) -> Entity<ToolSigningIn> {
        let tool_sign_in = cx.new(|_| ToolSigningIn::default());
        cx.observe(&tool_sign_in, |_, _, cx| cx.notify()).detach();
        tool_sign_in
    }

    fn observe_the_app(cx: &mut Context<Self>) {
        crate::updates::observe(cx).detach();
        // Settings says how dictation stands, and how far the model's download has got while it shows.
        crate::dictating::observe(cx, |_, cx| cx.notify()).detach();
        crate::dictating::observe_progress(cx, |t: &Self, _| t.settings_open()).detach();
        crate::dictating::keeping::observe(cx, Self::settings_open).detach();
        crate::settings::observe(cx, |_, cx| cx.notify()).detach();
    }

    fn observe_activation(window: &mut Window, cx: &mut Context<Self>) {
        // Coming back from another app is when someone reads the chat showing, and when Reduce Motion or a permission
        // may have changed, which macOS doesn't tell the app about.
        crate::permissions::read(cx);
        cx.observe_window_activation(window, |t, window, cx| {
            gpui_kit::base::apply_system_reduce_motion(cx);
            if window.is_window_active() {
                crate::permissions::read(cx);
                // GPUI sends no focus-out event for a field removed while the window was inactive.
                if window.focused(cx).is_some_and(|focus| !focus.is_rendered(window)) {
                    t.focus_what_shows(window, cx);
                }
            }
            dictation_ui::window_activation_changed(window.window_handle(), window.is_window_active(), cx);
            t.read_on_screen(window.is_window_active(), cx);
        })
        .detach();
    }

    pub fn linking(&self) -> &Linking {
        &self.linking
    }

    /// Each pane is told whether it's still drawn, which it is while connecting, since this is often in the middle of
    /// updating the window. A connection that's ready is told of by `refresh`.
    pub(super) fn set_linking(&mut self, linking: Linking, cx: &mut Context<Self>) {
        self.hub_update_asked = None;
        self.progress.change(&linking, cx);
        self.linking = linking;
        self.tell_tool_sign_in(cx);
        for pane in self.panes.values() {
            pane.update(cx, WorkspacePane::hub_went_away);
        }
        self.read_on_screen(self.in_front, cx);
    }

    pub(super) fn tell_tool_sign_in(&self, cx: &mut Context<Self>) {
        let hub = self.is_connected().then(|| self.linked.clone());
        self.tool_sign_in.update(cx, |signing_in, cx| signing_in.hub_is(hub, cx));
    }

    /// Caught up, which is when the app asks the hub anything.
    pub fn is_connected(&self) -> bool {
        matches!(self.linking, Linking::Ready)
    }

    /// Whether the view has observed `LinkState::CatchingUp` on the active connection.
    #[cfg(any(test, feature = "testing"))]
    pub fn is_catching_up(&self) -> bool {
        matches!(self.link.state(), client_core::link::LinkState::CatchingUp)
            && matches!(self.progress.stage, super::progress::ConnectionStage::Loading)
    }

    pub fn hub(&self) -> &Hub {
        &self.linked
    }

    pub fn feed(&self) -> Option<RecordsFeed> {
        self.linked.records()
    }

    pub fn show_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.notices.push(super::toasts::Notice::Error(message.into()));
        cx.notify();
    }

    pub fn records(&self) -> &Snapshot {
        &self.records
    }

    pub fn visible_workspaces(&self) -> Vec<&WorkspaceRow> {
        self.records.workspaces().iter().map(AsRef::as_ref).filter(|w| crate::sidebar::lists(w)).collect()
    }

    /// This needs the window, and a click handler is already inside a window update, so it runs just after whatever
    /// called it.
    pub(super) fn show_selected(&mut self, cx: &mut Context<Self>) {
        let (handle, this) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| t.make_selected_pane(window, cx));
            });
        });
    }

    /// None without a connection, when panes are kept but neither shown nor used.
    pub(super) fn selected_pane(&self) -> Option<Entity<WorkspacePane>> {
        if !matches!(self.linking, Linking::Ready) {
            return None;
        }
        self.selected().and_then(|id| self.panes.get(id).cloned())
    }
}
