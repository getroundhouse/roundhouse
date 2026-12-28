use std::path::{Path, PathBuf};

use connection_iroh::SecretKey;
use parking_lot::Mutex;
use public_address::{NameKey, NameKeyFailed, base64_text};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::certificate::{Certificate, Order};

const FILE: &str = "public-address.json";

/// What the hub keeps for its public address.
#[derive(Serialize, Deserialize)]
pub(crate) struct Kept {
    /// What the name's key is made from. The hub's name changes if this is lost.
    #[serde(with = "base64_text")]
    name_seed: [u8; 32],
    #[serde(with = "base64_text")]
    iroh_key: [u8; 32],
    /// When the hub last asked for DNS records, set before it asks. `None` once it knows it has none.
    pub(crate) registered_ms: Option<i64>,
    pub(crate) order: Option<Order>,
    pub(crate) certificate: Option<Certificate>,
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum KeptFailed {
    #[error("reading or writing {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    /// Says no more, since the file holds keys.
    #[error("{path} isn't in a form this build reads")]
    Unreadable { path: PathBuf },
    #[error("the system's random number generator failed")]
    Random,
    #[error("the hub is stopping")]
    Closed,
}

impl Kept {
    fn new() -> Result<Self, KeptFailed> {
        let mut name_seed = [0; 32];
        SystemRandom::new().fill(&mut name_seed).map_err(|_| KeptFailed::Random)?;
        let iroh_key = SecretKey::generate().to_bytes();
        Ok(Self { name_seed, iroh_key, registered_ms: None, order: None, certificate: None })
    }

    pub(crate) fn name_key(&self) -> Result<NameKey, NameKeyFailed> {
        NameKey::from_seed(&self.name_seed)
    }

    /// The key of the entrance's endpoint, which DNS gives to anyone. The hub's other endpoints have others.
    pub(crate) fn iroh_key(&self) -> SecretKey {
        SecretKey::from_bytes(&self.iroh_key)
    }
}

/// Where [`Kept`] is, in a file only the hub's user can read.
pub(crate) struct KeptFile {
    dir: PathBuf,
    closed: Mutex<bool>,
}

impl KeptFile {
    pub(crate) fn in_dir(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf(), closed: Mutex::new(false) }
    }

    /// `None` when the address has never been on.
    pub(crate) fn read(&self) -> Result<Option<Kept>, KeptFailed> {
        let path = self.dir.join(FILE);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| KeptFailed::Unreadable { path }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(KeptFailed::Io { path, source }),
        }
    }

    /// One it can't read is an error rather than replaced, since the hub's name is in it.
    pub(crate) fn read_or_new(&self) -> Result<Kept, KeptFailed> {
        self.read()?.map_or_else(Kept::new, Ok)
    }

    pub(crate) fn write(&self, kept: &Kept) -> Result<(), KeptFailed> {
        let closed = self.closed.lock();
        if *closed {
            return Err(KeptFailed::Closed);
        }
        let path = self.dir.join(FILE);
        serde_json::to_vec(kept)
            .map_err(std::io::Error::other)
            .and_then(|json| private_files::replace(&path, &json))
            .map_err(|source| KeptFailed::Io { path, source })
    }

    /// Refuses each write from now on, once one under way has ended.
    pub(crate) fn close(&self) {
        *self.closed.lock() = true;
    }
}
