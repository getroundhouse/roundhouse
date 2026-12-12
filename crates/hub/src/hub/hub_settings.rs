use std::sync::atomic::Ordering;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{HubSettings, HubSettingsChange};

use super::Hub;
use crate::browser_sessions::HubBrowser;

impl Hub {
    /// They're stored, so this is also how a hub that's starting picks up where the last one left off.
    pub(crate) fn carry_out(&self, settings: &HubSettings) {
        self.awake.want(settings.keep_awake);
        let allows = settings.allow_asked_in_full_access == Some(true);
        self.allows_asked_in_full_access.store(allows, Ordering::Relaxed);
        self.browser.turn(settings.browser_on == Some(true));
        self.computer_on.store(settings.computer_on == Some(true), Ordering::Relaxed);
    }

    pub(crate) fn allows_asked_in_full_access(&self) -> bool {
        self.allows_asked_in_full_access.load(Ordering::Relaxed)
    }

    /// Turning it off refuses a running agent's next use of an app, since each is asked first.
    pub(crate) fn computer_on(&self) -> bool {
        self.computer_on.load(Ordering::Relaxed)
    }

    /// One change at a time, so what's stored, what the hub does and what clients hear all change in the same order,
    /// however two clients' changes arrive.
    pub(crate) async fn hub_configure(&self, change: HubSettingsChange) -> Result<HubSettings, ApiError> {
        if change.browser_on == Some(true) && self.browser.can_run() == HubBrowser::CantRun {
            return Err(ApiError::new(ErrorCode::Unavailable, "Chrome for Testing has no build for the hub's machine"));
        }
        let _in_order = self.configuring.lock().await;
        let settings = self.blocking(move |store| store.change_hub_settings(&change)).await?;
        self.carry_out(&settings);
        self.notify(HubNotice::HubSettings(settings.clone()));
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::HubSettingsChange;

    use crate::browser_sessions::BrowserError;
    use crate::browser_sessions::tests::stand_in::with_a_stand_in;
    use crate::hub::tests::{hub_in, hub_in_again};

    fn browser(on: bool) -> HubSettingsChange {
        HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }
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
}
