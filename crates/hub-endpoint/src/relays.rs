use connection_iroh::{RelayConfig, RelayMap, RelayMode, RelayUrl, RelayUrlParseError};
use protocol::paths::ENV_RELAYS;

/// One for each region, as `infra/relay.tf` defines them.
pub(crate) const ROUNDHOUSE_RELAYS: &str = "https://usw1.relay.getroundhouse.dev";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relays {
    Roundhouse,
    Named(RelayUrls),
    /// Every connection is direct, and the endpoint binds only to loopback, which keeps it off the internet.
    None,
}

impl Relays {
    /// `otherwise` where [`ENV_RELAYS`] is unset or empty.
    pub fn from_env(env: impl Fn(&str) -> Option<String>, otherwise: Self) -> Result<Self, RelaysError> {
        match env(ENV_RELAYS).filter(|value| !value.trim().is_empty()) {
            Some(value) => RelayUrls::parse(&value).map(Self::Named),
            None => Ok(otherwise),
        }
    }

    pub(crate) fn urls(&self) -> Result<Option<RelayUrls>, RelaysError> {
        match self {
            Self::Roundhouse => RelayUrls::parse(ROUNDHOUSE_RELAYS).map(Some),
            Self::Named(urls) => Ok(Some(urls.clone())),
            Self::None => Ok(None),
        }
    }

    /// How an endpoint of the hub's uses them.
    pub fn mode(&self) -> Result<RelayMode, RelaysError> {
        Ok(self.urls()?.map_or(RelayMode::Disabled, |urls| urls.mode()))
    }

    pub(crate) fn any(&self) -> bool {
        match self {
            Self::Roundhouse | Self::Named(_) => true,
            Self::None => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayUrls(Vec<RelayUrl>);

impl RelayUrls {
    pub fn parse(value: &str) -> Result<Self, RelaysError> {
        let urls = value
            .split(',')
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(|url| {
                let not_a_relay = |why: String| RelaysError::NotARelay { url: url.to_owned(), why };
                let parsed: RelayUrl = url.parse().map_err(|e: RelayUrlParseError| not_a_relay(e.to_string()))?;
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

    /// An `http` relay isn't asked over QUIC which address the endpoint is seen at, since that needs a certificate,
    /// which a relay without TLS doesn't have, and the endpoint would wait out every try before it went online.
    pub(crate) fn mode(&self) -> RelayMode {
        let config = |url: &RelayUrl| match url.scheme() {
            "http" => RelayConfig::new(url.clone(), None),
            _ => RelayConfig::from(url.clone()),
        };
        RelayMode::Custom(self.0.iter().map(config).collect::<RelayMap>())
    }
}

#[derive(thiserror::Error, Debug, PartialEq, Eq)]
pub enum RelaysError {
    #[error("{ENV_RELAYS} names {url:?}, which isn't a relay's URL: {why}")]
    NotARelay { url: String, why: String },
    #[error("{ENV_RELAYS} names no relay, only commas")]
    None,
}
