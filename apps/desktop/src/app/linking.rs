//! The link connects, and connects again whenever the connection goes, as `client_core::link` says, and everything open
//! carries on on each connection it makes.

use client_core::link::{Link, LinkState};
use gpui_kit::{Context, Task};
use protocol::client::HubStatus;

use super::progress::{ConnectionStage, Progress};
use super::{AppView, ConnectionFailure, HubSource, Linking, StoppedHub, Unconnected, hub_source};

impl AppView {
    pub(super) fn start_link(
        hub: &mut HubSource,
        cx: &mut Context<Self>,
    ) -> (Progress, Link<HubSource>, client_core::Hub, Task<()>) {
        let progress = Progress::start(hub, cx);
        let starting = Progress::watch_start(hub, cx);
        let link = Link::start(hub.clone());
        let linked = link.hub();
        super::quitting::wait_for(&linked, cx);
        let changed = link.changed().clone();
        let following = cx.spawn(async move |this, cx| {
            let _starting = starting;
            while changed.recv_async().await.is_ok() {
                if this.update(cx, Self::link_changed).is_err() {
                    return;
                }
            }
        });
        (progress, link, linked, following)
    }

    /// Skip backoff, or reconnect when a workspace read failed on an otherwise healthy connection.
    pub(crate) fn try_again(&mut self, cx: &mut Context<Self>) {
        let state = self.link.state();
        if matches!(state, LinkState::Waiting(_) | LinkState::Stopped(_))
            || (state.is_ready()
                && self.feed().is_some_and(|feed| self.workspace_warning(&feed.snapshot(), cx).is_some()))
        {
            self.connect(cx);
        }
    }

    pub fn connect(&mut self, cx: &mut Context<Self>) {
        self.show_connecting(cx);
        self.link.connect_now();
    }

    /// Let a test switch devices through the live link. Replacing the hub connection
    /// directly would race the link publishing its previous connection.
    #[cfg(any(test, feature = "testing"))]
    pub fn connect_directly(
        &self,
        connect: impl Fn(&client_core::Introduction) -> client_core::Result<client_core::Connection> + Send + Sync + 'static,
    ) -> flume::Receiver<()> {
        let mut source = self.hub.clone().with_direct(connect);
        source.remote = None;
        let ready = self.linked.rounds();
        self.link.connect_with(source);
        ready
    }

    /// Connects again, in the way [`AppView::hub`] says.
    pub(crate) fn connect_anew(&mut self, cx: &mut Context<Self>) {
        self.show_connecting(cx);
        self.link.connect_with(self.hub.clone());
    }

    fn waiting_for_directory(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(records) = self.feed().map(|feed| feed.snapshot()) else { return false };
        if records.workspaces_loaded() {
            return false;
        }
        if let Some(error) = records.directory_error() {
            let why = client_core::refusals::couldnt_call("load workspaces", error);
            let failed = Linking::Failed(ConnectionFailure::of_follow(self.hub.remote.is_none(), why));
            if !same(&self.linking, &failed) {
                self.set_linking(failed, cx);
            }
        } else {
            self.progress.stage = ConnectionStage::Loading;
        }
        cx.notify();
        true
    }

    pub(super) fn link_changed(&mut self, cx: &mut Context<Self>) {
        let connected = self.link.take_connected();
        let state = self.link.state();
        if self.is_connected() && (!state.is_ready() || connected.is_some()) {
            self.progress.updating = self.hub_was_updating();
        }
        if let Some(status) = connected {
            self.connected(status.as_ref(), cx);
        }
        if !matches!(state, LinkState::Connecting(_)) {
            self.progress.forget_hub_start(cx);
        }
        // Keep the previous page until the directory can restore the selection.
        if state.is_ready() && self.waiting_for_directory(cx) {
            return;
        }
        match &state {
            LinkState::CatchingUp => self.progress.stage = ConnectionStage::Loading,
            LinkState::Connecting(_) if matches!(self.progress.stage, ConnectionStage::Starting) => {}
            LinkState::Ready | LinkState::Connecting(_) | LinkState::Stopped(_) | LinkState::Waiting(_) => {
                self.progress.stage = ConnectionStage::Connecting;
            }
        }
        if !state.is_connected() {
            self.forget_the_hub(cx);
        }
        if self.hub.remote.is_none() && failed_to_start(&state) {
            crate::updates::keep_without_the_hub(self.hub.build_version, cx);
        }
        let next =
            if self.preparing_restart() && matches!(state, LinkState::Stopped(Unconnected::Stopped(StoppedHub::Own))) {
                // The outgoing app holds its own hub stopped for the new version.
                Some(Linking::Connecting)
            } else {
                shown(state, self.progress.late(), self.progress.hears_hub_start(cx))
            };
        match next {
            Some(Linking::Ready) => {
                if !self.is_connected() {
                    self.progress.change(&Linking::Ready, cx);
                }
                self.linking = Linking::Ready;
                self.tell_tool_sign_in(cx);
            }
            Some(linking) if !same(&self.linking, &linking) => {
                self.set_linking(linking, cx);
                cx.notify();
            }
            Some(_) | None => {}
        }
        if !self.linked.caught_up() {
            // What's drawn from whether the hub has caught up, such as a dialog's Rename, reads it as it's drawn, so
            // it's drawn again whenever the link has stopped being caught up, even where nothing shown of the link
            // changes: Connecting was shown before the link knew, or its changes gathered into one, or a new
            // connection is catching up. The panes aren't told again, and what's shown of the link stays.
            cx.notify();
        }
        if !matches!(self.linking, Linking::Ready) {
            return;
        }
        if let Some(error) = self.link.take_errors().first() {
            self.show_error(error.to_string(), cx);
        }
        if let Some(feed) = self.feed() {
            self.refresh(&feed, cx);
        }
    }

    /// `status` is the hub's as it connected, for this machine's hub.
    fn connected(&mut self, status: Option<&HubStatus>, cx: &mut Context<Self>) {
        self.forget_the_hub(cx);
        self.opening = super::workspaces::Opening::default();
        // The link's changes gather into one, so the app may not have seen the last connection go. Until this one has
        // caught up, nothing is sent on either, and each pane holds what it would send.
        if matches!(self.linking, Linking::Ready) {
            self.set_linking(Linking::Connecting, cx);
        }
        if self.following_drafts.is_none() {
            self.following_drafts = Some(super::drafts::follow_drafts(&self.linked.drafts(), cx));
        }
        self.follow_projects(cx);
        if self.shown.is_none()
            && let Some(feed) = self.feed()
        {
            self.start_showing(&feed);
        }
        self.local_start = status.map(HubStatus::start);
        let Some(status) = status else { return };
        Self::keep_workers_of(status, cx);
        self.restarting_pid = hub_source::may_restart(status, self.hub.build_number).then_some(status.pid);
    }

    fn forget_the_hub(&mut self, cx: &mut Context<Self>) {
        self.restarting_pid = None;
        self.asking = None;
        self.drop_restart_question(cx);
    }
}

/// Keep the current screen through catch-up. A slow catch-up only warrants a warning if the link drops again. A hub
/// that says how its start goes has been reached, whatever went wrong on the attempt before.
fn shown(state: LinkState<Unconnected>, late: bool, hub_starting: bool) -> Option<Linking> {
    let problem = match state {
        LinkState::CatchingUp => return None,
        LinkState::Connecting(_) if hub_starting => return Some(Linking::Connecting),
        LinkState::Ready => return Some(Linking::Ready),
        LinkState::Stopped(problem) => Some(problem),
        LinkState::Connecting(None) => None,
        LinkState::Connecting(Some(problem)) | LinkState::Waiting(problem) => match problem {
            Unconnected::Failed(ref failure) if !failure.needs_attention() => None,
            Unconnected::Stopped(_) | Unconnected::Failed(_) => Some(problem),
        },
    };
    Some(match problem {
        Some(Unconnected::Failed(failure)) => Linking::Failed(failure),
        Some(Unconnected::Stopped(stopped)) => Linking::Stopped(stopped),
        None if late => Linking::Failed(ConnectionFailure::Unreachable),
        None => Linking::Connecting,
    })
}

/// Of this computer's hub. A connection that went is tried again by itself.
fn failed_to_start(state: &LinkState<Unconnected>) -> bool {
    matches!(
        state,
        LinkState::Stopped(
            Unconnected::Failed(ConnectionFailure::Local(_) | ConnectionFailure::DidntStart(_))
                | Unconnected::Stopped(StoppedHub::Own)
        )
    )
}

fn same(shown: &Linking, next: &Linking) -> bool {
    match (shown, next) {
        (Linking::Connecting, Linking::Connecting) => true,
        (Linking::Failed(was), Linking::Failed(is)) => was == is,
        (Linking::Stopped(was), Linking::Stopped(is)) => was == is,
        (Linking::Connecting | Linking::Ready | Linking::Failed(_) | Linking::Stopped(_), _) => false,
    }
}

#[cfg(test)]
mod tests {
    use local_hub::service::Manager;

    use super::*;

    #[test]
    fn transient_failures_share_one_wait_including_manual_retries() {
        for failure in [
            ConnectionFailure::Unreachable,
            ConnectionFailure::RemoteOther("lost records".into()),
            ConnectionFailure::Local("lost records".into()),
        ] {
            let lost = Unconnected::Failed(failure);
            for trying in
                [LinkState::Connecting(None), LinkState::Waiting(lost.clone()), LinkState::Connecting(Some(lost))]
            {
                assert!(matches!(shown(trying.clone(), false, false), Some(Linking::Connecting)));
                assert!(matches!(shown(trying, true, false), Some(Linking::Failed(ConnectionFailure::Unreachable))));
            }
        }
        assert!(shown(LinkState::CatchingUp, true, false).is_none());
    }

    #[test]
    fn a_hub_that_says_how_its_start_goes_replaces_what_the_last_attempt_found() {
        let stopped = Unconnected::Stopped(StoppedHub::Service(Manager::Launchd));
        let trying = || LinkState::Connecting(Some(stopped.clone()));
        assert!(matches!(shown(trying(), false, false), Some(Linking::Stopped(_))));
        assert!(matches!(shown(trying(), false, true), Some(Linking::Connecting)));
        assert!(matches!(shown(LinkState::Connecting(None), true, true), Some(Linking::Connecting)), "it isn't late");
        assert!(matches!(shown(LinkState::Waiting(stopped), false, true), Some(Linking::Stopped(_))), "it has gone");
    }

    #[test]
    fn a_problem_that_needs_action_appears_immediately() {
        let stopped = Unconnected::Stopped(StoppedHub::Service(Manager::Launchd));
        assert!(matches!(shown(LinkState::Waiting(stopped), false, false), Some(Linking::Stopped(_))));
        let failed = Unconnected::Failed(ConnectionFailure::Local("couldn't start".into()));
        assert!(matches!(
            shown(LinkState::Stopped(failed), false, false),
            Some(Linking::Failed(ConnectionFailure::Local(_)))
        ));
        let revoked = Unconnected::Failed(ConnectionFailure::Revoked);
        assert!(matches!(
            shown(LinkState::Waiting(revoked), false, false),
            Some(Linking::Failed(ConnectionFailure::Revoked))
        ));
    }

    /// Only this computer's hub, stopped for a person, has failed to start. Only then does the app's update go by
    /// nothing but the app's own release.
    #[test]
    fn only_this_computer_s_hub_stopped_for_a_person_failed_to_start() {
        let local = || Unconnected::Failed(ConnectionFailure::Local("couldn't start the hub".into()));
        let paired = || Unconnected::Failed(ConnectionFailure::Unreachable);

        assert!(failed_to_start(&LinkState::Stopped(local())));
        assert!(!failed_to_start(&LinkState::Waiting(local())), "a connection that went, tried again by itself");
        assert!(!failed_to_start(&LinkState::Connecting(Some(local()))), "trying again");
        assert!(!failed_to_start(&LinkState::Stopped(paired())), "a paired hub");
        assert!(!failed_to_start(&LinkState::Stopped(Unconnected::Failed(ConnectionFailure::Revoked))), "a paired hub");
        assert!(failed_to_start(&LinkState::Stopped(Unconnected::Stopped(StoppedHub::Own))), "stopped from the app");
        let stopped = Unconnected::Stopped(StoppedHub::Service(Manager::Launchd));
        assert!(!failed_to_start(&LinkState::Waiting(stopped)), "a stopped service, which is someone's to start");
    }

    #[test]
    fn a_hub_found_stopped_again_shows_as_it_did() {
        let service = || Linking::Stopped(StoppedHub::Service(Manager::Launchd));

        assert!(same(&service(), &service()));
        assert!(same(&Linking::Stopped(StoppedHub::Own), &Linking::Stopped(StoppedHub::Own)));
        assert!(!same(&service(), &Linking::Stopped(StoppedHub::Own)));
        assert!(!same(&Linking::Ready, &service()));
    }
}
