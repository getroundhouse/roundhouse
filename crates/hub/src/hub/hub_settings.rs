use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use protocol::client::switches::{SetOutcome, Switch, Switches};
use protocol::client::updates::Channel;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{HubSettings, HubSettingsChange};

use super::{Counted, Hub, off_thread};
use crate::browser_sessions::HubBrowser;
use crate::incoming::ClientAccess;
use crate::store::{Scan, SwitchEdit};

impl Hub {
    /// They're stored, so this is also how a hub that's starting picks up where the last one left off.
    pub(crate) fn carry_out(&self, settings: &HubSettings) {
        self.awake.want(settings.keep_awake);
        self.updates.configure(settings);
        let allows = settings.allow_asked_in_full_access == Some(true);
        self.allows_asked_in_full_access.store(allows, Ordering::Relaxed);
        self.browser.turn(settings.browser_on == Some(true));
        self.computer_on.store(settings.computer_on == Some(true), Ordering::Relaxed);
        self.codex_apps_on.store(settings.codex_apps_on == Some(true), Ordering::Relaxed);
        self.local_project_github.store(settings.local_project_github == Some(true), Ordering::Relaxed);
    }

    /// What a client sees of them, as the hub lists them, tells of a change or answers with them: no switch for what
    /// this hub can't do, which is run a browser where Chrome for Testing has no build for its machine, or update
    /// itself where it doesn't read the update feed. What's stored stays, for a hub that can.
    pub(crate) fn as_clients_see(&self, settings: HubSettings) -> HubSettings {
        HubSettings {
            browser_on: settings.browser_on.filter(|_| self.offers(Switch::Browser)),
            auto_update: settings.auto_update.filter(|_| self.offers(Switch::AutomaticUpdates)),
            update_channel: settings.update_channel.filter(|_| self.updates.updates_itself()),
            ..settings
        }
    }

    fn offers(&self, setting: Switch) -> bool {
        match setting {
            Switch::Browser => self.browser.can_run() == HubBrowser::CanRun,
            Switch::AutomaticUpdates => self.updates.updates_itself(),
            Switch::KeepAwake
            | Switch::AllowAskedInFullAccess
            | Switch::Computer
            | Switch::CodexApps
            | Switch::LocalProjectGithub => true,
        }
    }

    pub(crate) fn allows_asked_in_full_access(&self) -> bool {
        self.allows_asked_in_full_access.load(Ordering::Relaxed)
    }

    /// Turning it off refuses a running agent's next use of an app, since each is asked first.
    pub(crate) fn computer_on(&self) -> bool {
        self.computer_on.load(Ordering::Relaxed)
    }

    /// Takes effect on the next Codex launch, since Codex reads `features.apps` when starting a process and thread.
    pub(crate) fn codex_apps_on(&self) -> bool {
        self.codex_apps_on.load(Ordering::Relaxed)
    }

    pub(crate) async fn switches(&self, scan: Scan) -> Result<Switches, ApiError> {
        let settings = self.blocking(move |store| store.hub_settings_for(&scan)).await?;
        Ok(Switches::from(&self.as_clients_see(settings)))
    }

    pub(crate) async fn set_switch(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        setting: Switch,
        on: bool,
    ) -> Result<Option<SetOutcome>, ApiError> {
        self.set_preference(access, deadline, setting.change(on), self.offers(setting)).await
    }

    pub(crate) async fn set_update_channel(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        channel: Channel,
    ) -> Result<Option<()>, ApiError> {
        if channel == Channel::Unknown {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Unknown update channel"));
        }
        let change = HubSettingsChange { update_channel: Some(channel), ..HubSettingsChange::default() };
        match self.set_preference(access, deadline, change, self.updates.updates_itself()).await? {
            Some(SetOutcome::Applied) => Ok(Some(())),
            Some(SetOutcome::Unavailable) => {
                Err(ApiError::new(ErrorCode::Unavailable, "This hub doesn't read the update feed"))
            }
            None => Ok(None),
        }
    }

    async fn set_preference(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        change: HubSettingsChange,
        available: bool,
    ) -> Result<Option<SetOutcome>, ApiError> {
        access.authorize_registered()?;
        let hub = self.clone();
        let count = Counted::request(self);
        off_thread(move || {
            let _count = count;
            // Order edits through publication, without holding the database writer during effects.
            let Some(_order) = hub.configuring.try_lock_until(deadline) else { return Ok(None) };
            let edit =
                hub.store.set_preference(deadline, || access.authorize_registered(), available.then_some(&change))?;
            let outcome = match edit {
                SwitchEdit::TimedOut => return Ok(None),
                SwitchEdit::Unavailable => SetOutcome::Unavailable,
                SwitchEdit::Applied(settings) => {
                    hub.publish_settings(*settings, &change);
                    SetOutcome::Applied
                }
            };
            access.authorize()?;
            Ok::<_, ApiError>(Some(outcome))
        })
        .await
    }

    fn publish_settings(&self, settings: HubSettings, change: &HubSettingsChange) {
        self.carry_out(&settings);
        self.tell_settings(settings);
        self.switch_changes.send_replace(());
        // Even an explicit On that left the row unchanged wakes the update check.
        if change.auto_update == Some(true) {
            self.updates.clients.look_again();
        }
    }

    #[cfg(test)]
    pub(crate) async fn hub_configure(self: &Arc<Self>, change: HubSettingsChange) -> Result<HubSettings, ApiError> {
        let (access, _registration) = ClientAccess::for_test("settings");
        if let Some(channel) = change.update_channel {
            let deadline = Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
            self.set_update_channel(access.clone(), deadline, channel)
                .await?
                .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "Update channel unavailable"))?;
        }
        for (setting, value) in [
            (Switch::KeepAwake, change.keep_awake),
            (Switch::AllowAskedInFullAccess, change.allow_asked_in_full_access),
            (Switch::Browser, change.browser_on),
            (Switch::Computer, change.computer_on),
            (Switch::CodexApps, change.codex_apps_on),
            (Switch::LocalProjectGithub, change.local_project_github),
            (Switch::AutomaticUpdates, change.auto_update),
        ] {
            let Some(on) = value else { continue };
            let deadline = Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
            match self.set_switch(access.clone(), deadline, setting, on).await? {
                Some(SetOutcome::Applied) => {}
                None | Some(SetOutcome::Unavailable) => {
                    return Err(ApiError::new(ErrorCode::Unavailable, "Switch unavailable"));
                }
            }
        }
        Ok(self.as_clients_see(self.blocking(crate::store::Store::hub_settings).await?))
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::HubNotice;
    use protocol::model::HubSettingsChange;

    use crate::browser_sessions::BrowserError;
    use crate::browser_sessions::tests::stand_in::with_a_stand_in;
    use crate::hub::tests::{hub_in, hub_in_again, hub_running_no_browser};

    fn browser(on: bool) -> HubSettingsChange {
        HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }
    }

    #[tokio::test]
    async fn publication_holds_back_the_next_switch_but_releases_the_database_writer() {
        use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};

        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let api = HubSwitchesClient::new(hub.seven_for_test("phone", tokio::runtime::Handle::current()));
        let mut notices = hub.subscribe_feed();
        // Hold the last publication step until we've seen the notice that precedes it.
        let changes = hub.switch_changes.subscribe();
        let (held, ready) = tokio::sync::oneshot::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let reader = tokio::task::spawn_blocking(move || {
            let _reading = changes.borrow();
            held.send(()).unwrap();
            resume.recv_timeout(waiting::LIMIT).unwrap();
        });
        ready.await.unwrap();
        let saving = tokio::spawn(async move { api.set(Switch::Computer, true).await });
        let notice = waiting::task::for_signal("hub settings notice", notices.recv()).await.unwrap();
        assert!(matches!(notice.as_ref(), HubNotice::HubSettings(s) if s.computer_on == Some(true)));
        assert!(hub.computer_on());
        assert!(hub.configuring.try_lock().is_none());
        drop(hub.store.holding_writes());
        release.send(()).unwrap();
        reader.await.unwrap();
        assert_eq!(saving.await.unwrap(), Ok(SetOutcome::Applied));
        hub.hub_configure(Switch::Computer.change(false)).await.unwrap();
        assert!(!hub.computer_on());
    }

    /// A hub that starts carries out what's stored, as `run` has it do before anything else.
    #[tokio::test]
    async fn the_browser_opens_a_session_only_while_the_setting_has_it_on_through_other_changes_and_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        with_a_stand_in(dir.path());
        hub.carry_out(&hub.store.hub_settings().unwrap());
        let (w, s) = ("w".into(), "s".into());

        let at_first = hub.browser.chat_tab(&w, &s).await;
        let on = hub.hub_configure(browser(true)).await.unwrap();
        let opened = hub.browser.chat_tab(&w, &s).await.unwrap();
        let asleep = HubSettingsChange { keep_awake: Some(false), ..HubSettingsChange::default() };
        let other = hub.hub_configure(asleep).await.unwrap();
        let same = hub.browser.chat_tab(&w, &s).await.unwrap();
        hub.browser.stop().await;
        drop(hub);
        let again = hub_in_again(dir.path());
        again.carry_out(&again.store.hub_settings().unwrap());
        let restarted = again.browser.chat_tab(&w, &s).await;
        let off = again.hub_configure(browser(false)).await.unwrap();
        let refused = again.browser.chat_tab(&w, &s).await;
        again.browser.stop().await;

        assert!(matches!(at_first, Err(BrowserError::Off)), "{at_first:?}");
        assert_eq!([on.browser_on, other.browser_on, off.browser_on], [Some(true), Some(true), Some(false)]);
        assert_eq!(same.tab, opened.tab, "changing another setting left the browser as it was");
        assert!(restarted.is_ok(), "{restarted:?}");
        assert!(matches!(refused, Err(BrowserError::Off)), "{refused:?}");
    }

    /// Whatever it kept, as a hub moved to a machine Chrome for Testing has no build for would have, and whether it
    /// would update itself, where it doesn't read the update feed, as one a client started doesn't.
    #[tokio::test]
    async fn a_hub_keeps_off_and_says_nothing_of_a_browser_it_cant_run_or_of_updating_itself_where_it_doesnt_whatever_it_kept()
     {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_running_no_browser(dir.path());
        hub.store.change_hub_settings(&browser(true)).unwrap();
        let mut feed = hub.subscribe_feed();

        let answered = hub.hub_configure(HubSettingsChange { keep_awake: Some(false), ..HubSettingsChange::default() });
        let answered = answered.await.unwrap();
        let listed = hub.records_list().await.unwrap().hub_settings.unwrap();
        let told = std::sync::Arc::unwrap_or_clone(feed.try_recv().unwrap());
        let refused = hub.browser.chat_tab(&"w".into(), &"s".into()).await;

        let HubNotice::HubSettings(told) = told else { panic!("{told:?}") };
        assert!(matches!(refused, Err(BrowserError::Off)), "{refused:?}");
        let kept = hub.store.hub_settings().unwrap();
        assert_eq!((kept.browser_on, kept.auto_update), (Some(true), Some(true)), "what's stored stays");
        assert_eq!([answered.browser_on, listed.browser_on, told.browser_on], [None; 3]);
        assert_eq!([answered.auto_update, listed.auto_update, told.auto_update], [None; 3]);
        assert_eq!(
            [answered.keep_awake, listed.keep_awake, told.keep_awake],
            [false; 3],
            "the others say what they are"
        );
    }

    #[tokio::test]
    async fn codex_apps_starts_off_follows_the_setting_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        hub.carry_out(&hub.store.hub_settings().unwrap());
        assert!(!hub.codex_apps_on());

        let on = hub.hub_configure(HubSettingsChange { codex_apps_on: Some(true), ..Default::default() }).await;
        let on = on.unwrap();
        assert_eq!(on.codex_apps_on, Some(true));
        assert!(hub.codex_apps_on());

        drop(hub);
        let again = hub_in_again(dir.path());
        again.carry_out(&again.store.hub_settings().unwrap());
        assert!(again.codex_apps_on());

        let off = again.hub_configure(HubSettingsChange { codex_apps_on: Some(false), ..Default::default() }).await;
        let off = off.unwrap();
        assert_eq!(off.codex_apps_on, Some(false));
        assert!(!again.codex_apps_on());
    }
}
