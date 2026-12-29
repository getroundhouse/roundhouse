//! The hub's public address, `<hub>.<domain>`, and its services' names, `<service>.<hub>.<domain>`: the key they come
//! from, their certificate, and the entrance the gateway carries HTTPS to, as `docs/decisions/hub-public-name.md` says.
//!
//! Anyone on the internet can reach the entrance, and nothing here may lead them to the endpoint that clients and
//! workers dial, as `docs/decisions/public-address-on-a-separate-endpoint.md` says. So this crate can't depend on
//! `hub-endpoint`, which has that endpoint's key.

#![warn(clippy::wildcard_enum_match_arm)]

mod address;
mod certificate;
mod check;
mod entrance;
mod hello;
mod keeper;
mod kept;
mod oidc;
mod own_names;
mod registration;
#[cfg(test)]
mod tests;

pub use address::PublicAddress;
pub use keeper::PublicEntrance;
pub use oidc::{ForAws, Issuer, NotIssued};

/// Keeps a name for the hub whose data is in `dir`, which turning its address on does before anything else.
#[cfg(feature = "testing")]
pub fn keep_a_name(dir: &std::path::Path) -> Result<(), NotIssued> {
    let kept = kept::KeptFile::in_dir(dir);
    Ok(kept.write(&kept.read_or_new()?)?)
}

/// What hubs' public addresses are under.
pub(crate) const DOMAIN: &str = "roundhouse.systems";
