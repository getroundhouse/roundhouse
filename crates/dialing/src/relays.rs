use iroh::{RelayConfig, RelayMap, RelayMode, RelayUrl};
use protocol::paths::ENV_RELAYS;

/// The relays Roundhouse runs, one for each region, as `infra/relay.tf` defines them, which a hub uses unless
/// [`ENV_RELAYS`] names others. A test parses it, so [`Relays::Roundhouse`] always binds.
pub(crate) const ROUNDHOUSE_RELAYS: &str = "https://usw1.relay.getroundhouse.dev";

/// Which relays the hub's endpoint uses, which the tickets it makes name, so its workers use them too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relays {
    /// [`ROUNDHOUSE_RELAYS`], which a hub uses unless [`ENV_RELAYS`] names others.
    Roundhouse,
    /// The ones [`ENV_RELAYS`] names, as [`Relays::from_env`] reads them.
    Named(RelayUrls),
    /// None, so every connection is direct, and the endpoint binds only to loopback, at a port in the range it's
    /// given, [`crate::LOOPBACK_PORTS`] but for a test's, which keeps it off the internet. The endpoint the hub's own
    /// machine's workers dial is this, and a test's other endpoint too.
    None,
}

impl Relays {
    /// The relays `env` names in [`ENV_RELAYS`], or `otherwise` where it names none, as when it's unset or empty.
    pub fn from_env(env: impl Fn(&str) -> Option<String>, otherwise: Self) -> Result<Self, RelaysError> {
        match env(ENV_RELAYS).filter(|value| !value.trim().is_empty()) {
            Some(value) => RelayUrls::parse(&value).map(Self::Named),
            None => Ok(otherwise),
        }
    }

    /// The relays an endpoint on these binds with, or none for [`Relays::None`].
    pub(crate) fn urls(&self) -> Result<Option<RelayUrls>, RelaysError> {
        match self {
            Self::Roundhouse => RelayUrls::parse(ROUNDHOUSE_RELAYS).map(Some),
            Self::Named(urls) => Ok(Some(urls.clone())),
            Self::None => Ok(None),
        }
    }

    /// Whether the endpoint uses any, and so reaches the internet.
    pub(crate) fn any(&self) -> bool {
        match self {
            Self::Roundhouse | Self::Named(_) => true,
            Self::None => false,
        }
    }
}

/// One relay or more, each an `http` or `https` URL with a host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayUrls(Vec<RelayUrl>);

impl RelayUrls {
    /// The URLs in `value`, separated by commas, with spaces around each allowed.
    pub fn parse(value: &str) -> Result<Self, RelaysError> {
        let urls = value
            .split(',')
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(|url| {
                let not_a_relay = |why: String| RelaysError::NotARelay { url: url.to_owned(), why };
                let parsed: RelayUrl = url.parse().map_err(|e: iroh::RelayUrlParseError| not_a_relay(e.to_string()))?;
                if !matches!(parsed.scheme(), "http" | "https") {
                    return Err(not_a_relay("a relay's URL starts with https:// or http://".to_owned()));
                }
                if parsed.host_str().is_none_or(str::is_empty) {
                    return Err(not_a_relay("it names no host".to_owned()));
                }
                Ok(parsed)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if urls.is_empty() {
            return Err(RelaysError::None);
        }
        Ok(Self(urls))
    }

    /// The relay mode an endpoint on these binds with. An `https` relay is asked, over QUIC, which address the endpoint
    /// is seen at, which upstream's relay answers on UDP 7842 when its config turns that on. An `http` relay isn't, since that needs a certificate the
    /// endpoint can check, which a relay without TLS, such as one run for development or a test, doesn't have, and
    /// the endpoint would wait out every try before it went online.
    pub(crate) fn mode(&self) -> RelayMode {
        let config = |url: &RelayUrl| match url.scheme() {
            "http" => RelayConfig::new(url.clone(), None),
            _ => RelayConfig::from(url.clone()),
        };
        RelayMode::Custom(self.0.iter().map(config).collect::<RelayMap>())
    }
}

/// Why [`ENV_RELAYS`] names no relays a hub can use.
#[derive(thiserror::Error, Debug, PartialEq, Eq)]
pub enum RelaysError {
    #[error("{ENV_RELAYS} names {url:?}, which isn't a relay's URL: {why}")]
    NotARelay { url: String, why: String },
    #[error("{ENV_RELAYS} names no relay, only commas")]
    None,
}
