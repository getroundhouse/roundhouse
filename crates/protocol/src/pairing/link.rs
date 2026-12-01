//! The link a phone opens to pair with a hub, from a QR code its camera reads.
//!
//! `roundhouse://pair?v=1&name=…&key=…&relay=…&addr=…&code=…`. `key` is the hub's iroh key and `relay` its home relay,
//! which a device dials by, `addr` is where it is directly, written only for a hub with no relay, and `code` is what the
//! device says on the connection that pairs it. `v` is the link's own version, apart from the protocol's: a link with a
//! higher one is refused, so an older app says to update rather than misread it, and parameters this build doesn't know
//! are ignored, so a newer hub can add some without a new version. A hub of a build that paired over TLS wrote `fp` and
//! `host`, which this build ignores, and no `key`, so a link of one says the hub can't be paired with by key.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::PairingCode;

/// The version of the link's format this build writes, and the newest it reads. Raising it means raising
/// [`crate::client::CLIENT_PROTOCOL_VERSION`] too, since a hub's reply to `pairing_start` carries a link, and a client that can't read
/// the link can't read the reply. A link without `fp` and `host`, which a hub with no TLS listener writes, is read by a
/// client of a build that wants them as one with no fingerprint, so that client can't read the reply, which
/// `docs/principles/versions.md` calls a break of the reply, left unversioned: only the client that shows a link to pair
/// another device reads one, and that client updates with the hub it starts.
pub const LINK_VERSION: u32 = 1;

const PREFIX: &str = "roundhouse://pair?";

/// Everything a phone needs to pair with a hub. A record: [`PairingLink::parse`] checks a link it's given, and a
/// hub fills one in from what it knows. On the wire, it's the link's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingLink {
    /// What the hub's machine is called, for people.
    pub hub_name: String,
    /// The hub's iroh key, as iroh writes it, which a connection to the hub has to prove, so a device dials no other.
    pub hub_key: String,
    /// The URL of the hub's home relay, or none for a hub that has reached none, which a device then can't reach from
    /// another network.
    pub relay: Option<String>,
    /// Where the hub is directly, which a link names only for a hub with no relay, so a device on its network still
    /// reaches it. With a relay, iroh finds the direct path itself.
    pub direct: Vec<std::net::SocketAddr>,
    pub code: PairingCode,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("this isn't a Roundhouse pairing link")]
    NotALink,
    #[error("this pairing link is from a newer version of Roundhouse, with link version {0}. Update to use it")]
    Newer(u32),
    #[error("this pairing link has no {0}")]
    Missing(&'static str),
    #[error("this pairing link's {0} isn't valid")]
    Invalid(&'static str),
}

impl PairingLink {
    pub fn parse(link: &str) -> Result<PairingLink, LinkError> {
        let prefix = link.get(..PREFIX.len()).filter(|prefix| prefix.eq_ignore_ascii_case(PREFIX));
        let query = prefix.map(|_| &link[PREFIX.len()..]).ok_or(LinkError::NotALink)?;
        let query = query.split_once('#').map_or(query, |(query, _)| query);
        let (mut version, mut hub_name, mut code) = (None, None, None);
        let (mut hub_key, mut relay, mut direct) = (None, None, Vec::new());
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = || decode(value).ok_or(LinkError::Invalid(field_name(key)));
            match key {
                "v" => version = version.or(Some(value()?)),
                "name" => hub_name = hub_name.or(Some(value()?)),
                "key" => hub_key = hub_key.or(Some(value()?)),
                "relay" => relay = relay.or(Some(value()?)),
                "addr" => direct.push(value()?.parse().map_err(|_| LinkError::Invalid("address"))?),
                "code" => code = code.or(Some(value()?)),
                _ => {}
            }
        }
        let version = version.ok_or(LinkError::Missing("version"))?;
        match version.parse::<u32>() {
            Ok(LINK_VERSION) => {}
            Ok(newer) if newer > LINK_VERSION => return Err(LinkError::Newer(newer)),
            Ok(_) | Err(_) => return Err(LinkError::Invalid("version")),
        }
        let hub_name = hub_name.filter(|name| !name.is_empty()).ok_or(LinkError::Missing("hub name"))?;
        let hub_key = hub_key.ok_or(LinkError::Missing("hub key"))?;
        if !is_hub_key(&hub_key) {
            return Err(LinkError::Invalid("hub key"));
        }
        let relay = relay.filter(|relay| !relay.is_empty());
        let code = PairingCode::from(code.filter(|code| !code.is_empty()).ok_or(LinkError::Missing("code"))?);
        Ok(PairingLink { hub_name, hub_key, relay, direct, code })
    }
}

impl fmt::Display for PairingLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{PREFIX}v={LINK_VERSION}&name={}", Encoded(&self.hub_name))?;
        write!(f, "&key={}", Encoded(&self.hub_key))?;
        if let Some(relay) = &self.relay {
            write!(f, "&relay={}", Encoded(relay))?;
        }
        for addr in &self.direct {
            write!(f, "&addr={}", Encoded(&addr.to_string()))?;
        }
        write!(f, "&code={}", Encoded(self.code.as_str()))
    }
}

impl Serialize for PairingLink {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PairingLink {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        PairingLink::parse(&String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

fn field_name(key: &str) -> &'static str {
    match key {
        "v" => "version",
        "name" => "hub name",
        "key" => "hub key",
        "relay" => "relay",
        "addr" => "address",
        _ => "code",
    }
}

/// An iroh key as iroh writes it: 64 hexadecimal digits, which is all a hub's key can be, so a link that says another
/// thing names no hub.
fn is_hub_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Leaves only what a URL never needs escaped, plus the colon in `host:port`. The rest is percent-encoded, including
/// `+`, which some readers take as a space.
struct Encoded<'a>(&'a str);

impl fmt::Display for Encoded<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b':') {
                write!(f, "{}", char::from(byte))?;
            } else {
                write!(f, "%{byte:02X}")?;
            }
        }
        Ok(())
    }
}

/// Undoes percent-encoding. `+` stays a `+`. `None` if an escape is broken or the result isn't UTF-8.
fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let hex = std::str::from_utf8(after.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUB_KEY: &str = "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6";

    fn link() -> PairingLink {
        PairingLink {
            hub_name: "Ada’s MacBook Pro".to_string(),
            hub_key: HUB_KEY.to_string(),
            relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
            direct: Vec::new(),
            code: PairingCode::from("c0de"),
        }
    }

    #[test]
    fn a_link_reads_as_a_url_with_the_hubs_key_and_relay() {
        assert_eq!(
            link().to_string(),
            format!(
                "roundhouse://pair?v=1&name=Ada%E2%80%99s%20MacBook%20Pro&key={HUB_KEY}&relay=https:%2F%2Fusw1.relay.getroundhouse.dev%2F&code=c0de"
            )
        );
    }

    /// A hub with no relay says where it is directly, so a device on its network still reaches it.
    #[test]
    fn a_hub_with_no_relay_names_where_it_is_directly() {
        let direct = PairingLink { relay: None, direct: vec!["127.0.0.1:20001".parse().unwrap()], ..link() };

        let text = direct.to_string();

        assert!(text.contains("&addr=127.0.0.1:20001") && !text.contains("relay"), "{text}");
        assert_eq!(PairingLink::parse(&text), Ok(direct));
    }

    #[test]
    fn parameters_this_build_does_not_know_are_ignored() {
        let newer = format!("{}&later=example&host=10.0.0.2:7867&fp=abc#later", link());

        let parsed = PairingLink::parse(&newer).unwrap();

        assert_eq!(parsed, link());
    }

    /// A hub of a build that paired over TLS wrote a fingerprint and hosts, and no key, so there's nothing to dial it by.
    #[test]
    fn a_link_of_a_hub_that_paired_over_tls_has_no_key_to_dial_by() {
        let old = "roundhouse://pair?v=1&name=hub&fp=q3B0ZWxsZXJzLWZpbmdlcnByaW50LXNoYTI1Ni1oYXN&code=c0de&host=hub.local:7867";

        assert_eq!(PairingLink::parse(old), Err(LinkError::Missing("hub key")));
    }

    #[test]
    fn a_link_from_a_newer_format_says_so() {
        let newer = link().to_string().replace("v=1", "v=2");

        assert_eq!(PairingLink::parse(&newer), Err(LinkError::Newer(2)));
    }

    #[test]
    fn what_a_link_needs_is_checked() {
        let without = |part: &str| link().to_string().replace(part, "");

        assert_eq!(PairingLink::parse("https://example.com/pair?v=1"), Err(LinkError::NotALink));
        assert_eq!(PairingLink::parse(&without("v=1&")), Err(LinkError::Missing("version")));
        assert_eq!(PairingLink::parse(&without("&code=c0de")), Err(LinkError::Missing("code")));
        assert_eq!(PairingLink::parse(&link().to_string().replace(HUB_KEY, "abc")), Err(LinkError::Invalid("hub key")));
        let addr = format!("{}&addr=not-an-address", link());
        assert_eq!(PairingLink::parse(&addr), Err(LinkError::Invalid("address")));
        let broken = link().to_string().replace("%E2%80%99", "%E2%8");
        assert_eq!(PairingLink::parse(&broken), Err(LinkError::Invalid("hub name")));
    }
}
