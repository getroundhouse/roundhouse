use std::fmt;
use std::str::FromStr;

use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::Encoding;
use data_encoding_macro::new_encoding;

/// Its letters are all lowercase, as a hostname's have to be to read the same everywhere.
const Z_BASE_32: Encoding = new_encoding! {
    symbols: "ybndrfg8ejkmcpqxot1uwisza345h769",
};

/// The `<hub>` in a hub's public address: the SHA-256 hash of the public half of a key the hub keeps only for this.
/// It's written in z-base-32, whose 52 characters fit in one label of a hostname.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HubName([u8; 32]);

#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
#[error("not a hub's name")]
pub struct NotAHubName;

impl HubName {
    pub(crate) fn hash_of(key: &[u8]) -> Self {
        let mut hash = [0; 32];
        hash.copy_from_slice(digest(&SHA256, key).as_ref());
        Self(hash)
    }

    /// The hub in `<service>.<hub>.<domain>`, all in lowercase. Which services there are is up to the hub.
    pub fn in_hostname(hostname: &str, domain: &str) -> Option<Self> {
        let (service, hub) = hostname.strip_suffix(domain)?.strip_suffix('.')?.split_once('.')?;
        if service.is_empty() {
            return None;
        }
        hub.parse().ok()
    }
}

impl FromStr for HubName {
    type Err = NotAHubName;

    /// Reads only the form [`fmt::Display`] writes, so each hub has one name.
    fn from_str(name: &str) -> Result<Self, NotAHubName> {
        let hash = Z_BASE_32.decode(name.as_bytes()).map_err(|_| NotAHubName)?;
        hash.try_into().map(Self).map_err(|_| NotAHubName)
    }
}

impl fmt::Display for HubName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Z_BASE_32.encode_write(&self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hash of no bytes, as another z-base-32 encoder writes it.
    const NAME: &str = "hqaceowa9oqbjgz56urj1573rou4hoxrc1p3gufr1scts6n1zbko";

    #[test]
    fn a_name_is_52_characters_of_z_base_32() {
        let hub = HubName::hash_of(b"");

        assert_eq!(hub.to_string(), NAME);
        assert_eq!(NAME.parse(), Ok(hub));
    }

    #[test]
    fn a_name_reads_only_as_its_written() {
        let short = &NAME[..51];
        // The last character has four bits to spare, and `t` is the same hash with one of them set.
        let spare = format!("{short}t");

        for other in ["", short, &format!("{NAME}y"), &NAME.to_uppercase(), &spare, &format!("{short}l")] {
            assert_eq!(other.parse::<HubName>(), Err(NotAHubName), "{other}");
        }
    }

    #[test]
    fn a_hostname_has_one_label_for_the_service_and_one_for_the_hub() {
        let hub = |hostname: &str| HubName::in_hostname(hostname, "hubs.example");

        assert_eq!(hub(&format!("oidc.{NAME}.hubs.example")), NAME.parse().ok());

        for other in [
            format!("{NAME}.hubs.example"),
            format!(".{NAME}.hubs.example"),
            format!("a.b.{NAME}.hubs.example"),
            format!("oidc.{NAME}.other.example"),
            format!("oidc.{NAME}hubs.example"),
            format!("oidc.{NAME}"),
            "oidc.hub.hubs.example".to_owned(),
            "hubs.example".to_owned(),
        ] {
            assert_eq!(hub(&other), None, "{other}");
        }
    }
}
