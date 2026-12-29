use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use protocol::client::ApiError;
use protocol::client::switches::{SetOutcome, Switch, Switches};
use protocol::client::updates::{Channel, UpdateRefusal, UpdateResult};
use protocol::model::HubSettings;

use super::{Counted, Hub, off_thread};
use crate::browser_sessions::HubBrowser;
use crate::incoming::ClientAccess;
use crate::store::{Preference, Preferences, Scan, StoreError};

impl Hub {
    /// They're stored, so this is also how a hub that's starting picks up where the last one left off.
    pub(crate) fn carry_out(&self, saved: &Preferences) {
        let settings = &saved.settings;
        self.awake.want(settings.keep_awake);
        self.updates.configure(saved);
        self.browser.turn(settings.browser_on == Some(true));
        self.computer_on.store(settings.computer_on == Some(true), Ordering::Relaxed);
        self.codex_apps_on.store(settings.codex_apps_on == Some(true), Ordering::Relaxed);
        self.local_project_github.store(settings.local_project_github == Some(true), Ordering::Relaxed);
        self.public_address.turn(saved.switches.public_address_on == Some(true));
        self.title_updates.enable(saved.switches.keep_titles_up_to_date == Some(true));
    }

    /// What a client sees of them, as the hub lists them, tells of a change or answers with them: no switch for what
    /// this hub can't do, which is run a browser where Chrome for Testing has no build for its machine, or update
    /// itself where it doesn't read the update feed. What's stored stays, for a hub that can.
    pub(crate) fn as_clients_see(&self, settings: HubSettings) -> HubSettings {
        HubSettings {
            browser_on: settings.browser_on.filter(|_| self.offers(Switch::Browser)),
            auto_update: settings.auto_update.filter(|_| self.offers(Switch::AutomaticUpdates)),
            ..settings
        }
    }

    fn offers(&self, setting: Switch) -> bool {
        match setting {
            Switch::Browser => self.browser.can_run() == HubBrowser::CanRun,
            Switch::AutomaticUpdates => self.updates.updates_itself(),
            // A role works only through the public address.
            Switch::PublicAddress | Switch::LocalProjectAws => self.public_address.can_be_on(),
            Switch::KeepAwake
            | Switch::AllowAskedInFullAccess
            | Switch::Computer
            | Switch::CodexApps
            | Switch::LocalProjectGithub
            | Switch::KeepTitlesUpToDate
            | Switch::UsageCreditModels => true,
        }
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
        let saved = self.blocking(move |store| store.preferences_for(&scan)).await?;
        let offered = |setting| saved.switches.value(setting).filter(|_| self.offers(setting));
        Ok(Switches {
            browser_on: offered(Switch::Browser),
            auto_update: offered(Switch::AutomaticUpdates),
            public_address_on: offered(Switch::PublicAddress),
            local_project_aws: offered(Switch::LocalProjectAws),
            ..saved.switches
        })
    }

    pub(crate) async fn set_switch(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        setting: Switch,
        on: bool,
    ) -> rrpc::Result<SetOutcome> {
        access.registered()?;
        if !self.offers(setting) {
            return Ok(SetOutcome::Unavailable);
        }

        self.set_preference(access, deadline, Preference::Switch(setting, on)).await?;
        Ok(SetOutcome::Applied)
    }

    pub(crate) async fn set_update_channel(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        channel: Channel,
    ) -> rrpc::Result<UpdateResult> {
        access.registered()?;
        if channel == Channel::Unknown {
            return Ok(Err(UpdateRefusal::UnknownChannel));
        }
        if !self.updates.updates_itself() {
            return Ok(Err(UpdateRefusal::NotManaged));
        }
        self.set_preference(access, deadline, Preference::UpdateChannel(channel)).await?;
        Ok(Ok(()))
    }

    async fn set_preference(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        change: Preference,
    ) -> rrpc::Result<()> {
        let hub = self.clone();
        let count = Counted::request(self);
        off_thread(move || -> Result<_, StoreError> {
            let _count = count;
            // Order edits through publication, without holding the database writer during effects.
            let Some(_order) = hub.configuring.try_lock_until(deadline) else { return Ok(Err(rrpc::Error::Timeout)) };
            let saved = match hub.store.set_preference(deadline, || access.registered(), change)? {
                Ok(saved) => saved,
                Err(error) => return Ok(Err(error)),
            };
            hub.publish_preferences(saved, change);
            Ok(access.authorize())
        })
        .await
        .map_err(|_| rrpc::Error::Internal)?
    }

    /// For a change a person approved in a chat. `false` if it's that way already.
    pub(super) async fn turn_approved_switch(self: &Arc<Self>, setting: Switch, on: bool) -> Result<bool, ApiError> {
        let hub = self.clone();
        off_thread(move || -> Result<_, StoreError> {
            let _order = hub.configuring.lock();
            let saved = hub.store.turn(setting, on)?;
            Ok(saved.map(|saved| hub.publish_preferences(saved, Preference::Switch(setting, on))).is_some())
        })
        .await
    }

    fn publish_preferences(&self, saved: Preferences, change: Preference) {
        self.carry_out(&saved);
        self.tell_settings(saved.settings);
        self.switch_changes.send_replace(());
        if matches!(change, Preference::Switch(Switch::UsageCreditModels, _)) {
            self.model_lists.notify_catalog_changed();
        }
        // Even an explicit On that left the row unchanged wakes the update check.
        if matches!(change, Preference::Switch(Switch::AutomaticUpdates, true)) {
            self.updates.clients.look_again();
        }
    }

    #[cfg(test)]
    pub(crate) async fn set_test_switch(self: &Arc<Self>, setting: Switch, on: bool) {
        let (access, _registration) = ClientAccess::for_test("settings");
        let deadline = Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
        assert_eq!(self.set_switch(access, deadline, setting, on).await, Ok(SetOutcome::Applied));
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::HubNotice;
    use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};

    use crate::browser_sessions::BrowserError;
    use crate::browser_sessions::tests::stand_in::with_a_stand_in;
    use crate::hub::tests::{hub_in, hub_in_again, hub_running_no_browser};

    #[tokio::test]
    async fn publication_holds_back_the_next_switch_but_releases_the_database_writer() {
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
        hub.set_test_switch(Switch::Computer, false).await;
        assert!(!hub.computer_on());
    }

    /// A hub that starts carries out what's stored, as `run` has it do before anything else.
    #[tokio::test]
    async fn the_browser_opens_a_session_only_while_the_setting_has_it_on_through_other_changes_and_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        with_a_stand_in(dir.path());
        hub.carry_out(&hub.store.preferences().unwrap());
        let (w, s) = ("w".into(), "s".into());

        let at_first = hub.browser.chat_tab(&w, &s).await;
        hub.set_test_switch(Switch::Browser, true).await;
        let on = hub.store.hub_settings().unwrap();
        let opened = hub.browser.chat_tab(&w, &s).await.unwrap();
        hub.set_test_switch(Switch::KeepAwake, false).await;
        let other = hub.store.hub_settings().unwrap();
        let same = hub.browser.chat_tab(&w, &s).await.unwrap();
        hub.browser.stop().await;
        drop(hub);
        let again = hub_in_again(dir.path());
        again.carry_out(&again.store.preferences().unwrap());
        let restarted = again.browser.chat_tab(&w, &s).await;
        again.set_test_switch(Switch::Browser, false).await;
        let off = again.store.hub_settings().unwrap();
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
        hub.store.seed_switch(Switch::Browser, true).unwrap();
        let mut feed = hub.subscribe_feed();

        let client = HubSwitchesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
        assert_eq!(client.set(Switch::KeepAwake, false).await, Ok(SetOutcome::Applied));
        let current = client.current().snapshot().await.unwrap();
        let listed = hub.records_list().await.unwrap().hub_settings.unwrap();
        let told = std::sync::Arc::unwrap_or_clone(feed.try_recv().unwrap());
        let refused = hub.browser.chat_tab(&"w".into(), &"s".into()).await;

        let HubNotice::HubSettings(told) = told else { panic!("{told:?}") };
        assert!(matches!(refused, Err(BrowserError::Off)), "{refused:?}");
        let kept = hub.store.hub_settings().unwrap();
        assert_eq!((kept.browser_on, kept.auto_update), (Some(true), Some(true)), "what's stored stays");
        assert_eq!([current.browser_on, listed.browser_on, told.browser_on], [None; 3]);
        assert_eq!([current.auto_update, listed.auto_update, told.auto_update], [None; 3]);
        assert_eq!(
            [current.keep_awake, listed.keep_awake, told.keep_awake],
            [false; 3],
            "the others say what they are"
        );
    }

    #[tokio::test]
    async fn codex_apps_starts_off_follows_the_setting_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        hub.carry_out(&hub.store.preferences().unwrap());
        assert!(!hub.codex_apps_on());

        hub.set_test_switch(Switch::CodexApps, true).await;
        let on = hub.store.hub_settings().unwrap();
        assert_eq!(on.codex_apps_on, Some(true));
        assert!(hub.codex_apps_on());

        drop(hub);
        let again = hub_in_again(dir.path());
        again.carry_out(&again.store.preferences().unwrap());
        assert!(again.codex_apps_on());

        again.set_test_switch(Switch::CodexApps, false).await;
        let off = again.store.hub_settings().unwrap();
        assert_eq!(off.codex_apps_on, Some(false));
        assert!(!again.codex_apps_on());
    }
}
