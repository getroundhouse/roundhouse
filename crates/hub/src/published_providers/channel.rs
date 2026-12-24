use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::client::HubStart;
use protocol::paths::DESKTOP_SETTINGS_FILE;
use update_feed::Channel;

use super::keeping::NoProvider;
use crate::hub::UpdateFeed;
use crate::store::Store;

#[derive(Clone)]
pub(crate) enum ProviderChannel {
    Service(Arc<Store>),
    Desktop(PathBuf),
    Stable,
}

impl ProviderChannel {
    pub(crate) fn for_hub(start: HubStart, store: &Arc<Store>, data_dir: &Path) -> Self {
        match start {
            HubStart::AsService => Self::Service(store.clone()),
            HubStart::OnDemand => Self::Desktop(data_dir.join(DESKTOP_SETTINGS_FILE)),
            HubStart::ByHand => Self::Stable,
        }
    }

    /// Read on the installer's blocking thread, since either choice can change while the hub runs.
    pub(super) fn current(&self) -> Result<Channel, NoProvider> {
        match self {
            Self::Service(store) => {
                let saved = store.preferences().map_err(|why| NoProvider::Settings(Box::new(why)))?;
                UpdateFeed::channel(saved.channel).ok_or(NoProvider::UnknownChannel)
            }
            Self::Desktop(path) => Ok(desktop_channel(path)),
            Self::Stable => Ok(Channel::Stable),
        }
    }
}

fn desktop_channel(path: &Path) -> Channel {
    #[derive(serde::Deserialize)]
    struct Settings {
        update_channel: Channel,
    }

    // The desktop also follows Stable for missing, unreadable or unknown settings.
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
        .map_or_default(|settings| settings.update_channel)
}

#[cfg(test)]
mod tests {
    use protocol::client::updates::{Channel as Saved, HubUpdatesClient};

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::store::Preference;

    #[tokio::test]
    async fn only_an_on_demand_hub_follows_the_local_desktop_and_a_service_follows_its_saved_choice() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        hub.updates.read_from(UpdateFeed::unserved(), "0.1.8", dir.path().join("service"));
        let api = HubUpdatesClient::new(hub.seven_for_test("desktop", tokio::runtime::Handle::current()));
        let channel = |start| ProviderChannel::for_hub(start, hub.store(), dir.path());
        let settings = dir.path().join("settings.json");
        let app = channel(HubStart::OnDemand);
        let service = channel(HubStart::AsService);
        assert_eq!(app.current().unwrap(), Channel::Stable);

        std::fs::write(&settings, r#"{"notify":false,"update_channel":"edge"}"#).unwrap();
        assert_eq!(app.current().unwrap(), Channel::Edge);
        assert_eq!(service.current().unwrap(), Channel::Stable);

        assert_eq!(api.set_channel(Saved::Edge).await, Ok(Ok(())));
        assert_eq!(service.current().unwrap(), Channel::Edge);
        assert_eq!(channel(HubStart::ByHand).current().unwrap(), Channel::Stable);

        for contents in [r#"{"update_channel":"stable"}"#, r#"{"update_channel":"future"}"#, "{}", "{"] {
            std::fs::write(&settings, contents).unwrap();
            assert_eq!(app.current().unwrap(), Channel::Stable);
        }
        assert_eq!(channel(HubStart::AsService).current().unwrap(), Channel::Edge);
        assert_eq!(api.set_channel(Saved::Stable).await, Ok(Ok(())));
        assert_eq!(service.current().unwrap(), Channel::Stable);

        let deadline = std::time::Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
        hub.store().set_preference(deadline, || Ok(()), Preference::UpdateChannel(Saved::Unknown)).unwrap().unwrap();
        assert!(matches!(service.current(), Err(NoProvider::UnknownChannel)));
    }
}
