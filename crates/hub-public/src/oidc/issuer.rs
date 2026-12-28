use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::WorkloadToken;
use public_address::{HubName, NameKeyFailed};

use super::files::Files;
use super::signing_key::{SigningKey, SigningKeyFailed};
use super::token::{self, ForAws};
use crate::DOMAIN;
use crate::kept::{KeptFailed, KeptFile};
use crate::own_names::OIDC;

/// Signs the hub's tokens, with the key whose public half its public address shows.
pub struct Issuer {
    dir: PathBuf,
    domain: String,
    /// Read or made when it's first needed, and then the same for as long as the hub runs, so a token always matches
    /// what's shown.
    key: Mutex<Option<Arc<SigningKey>>>,
}

#[derive(thiserror::Error, Debug)]
pub enum NotIssued {
    #[error("the hub has never had a public address")]
    NoAddress,
    #[error(transparent)]
    Kept(#[from] KeptFailed),
    #[error(transparent)]
    Name(#[from] NameKeyFailed),
    #[error(transparent)]
    Key(#[from] SigningKeyFailed),
    #[error("writing it as JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl Issuer {
    pub fn in_dir(data_dir: &Path) -> Self {
        Self::on_domain(data_dir, DOMAIN.to_owned())
    }

    pub(crate) fn on_domain(data_dir: &Path, domain: String) -> Self {
        Self { dir: data_dir.to_path_buf(), domain, key: Mutex::new(None) }
    }

    /// Reads files, so not on an async thread. The first call can take a second, to make the key.
    ///
    /// Call it only while the hub's public address is on, since AWS reads the key from there. AWS remembers the key for
    /// a while, so it can still take a token after the address is turned off.
    pub fn token_for_aws(&self, asked: &ForAws<'_>) -> Result<WorkloadToken, NotIssued> {
        let kept = KeptFile::in_dir(&self.dir).read()?.ok_or(NotIssued::NoAddress)?;
        let hub = kept.name_key()?.public().hub();
        token::signed(&self.url(hub), &*self.key()?, asked)
    }

    pub(crate) fn files(&self, hub: HubName) -> Result<Files, NotIssued> {
        Ok(Files::new(&self.url(hub), self.key()?.public())?)
    }

    /// What AWS knows the hub by. An identity provider someone has made in their account has it, so it can't change.
    fn url(&self, hub: HubName) -> String {
        format!("https://{OIDC}.{}", hub.hostname(&self.domain))
    }

    fn key(&self) -> Result<Arc<SigningKey>, SigningKeyFailed> {
        let mut kept = self.key.lock();
        if let Some(key) = &*kept {
            return Ok(key.clone());
        }
        let key = Arc::new(SigningKey::read_or_make(&self.dir)?);
        *kept = Some(key.clone());
        Ok(key)
    }
}
