use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use fetching::{FetchError, Fetcher, FolderLock};
use tracing::info;

use super::folder::removed;
use super::{Build, Builds};
use crate::Version;
use crate::listing::{self, ListingError};
use crate::unpacking::{UnpackError, unpack};

/// How long a download can go without a byte before it fails. It has no limit as a whole, since that depends on the
/// connection, as the hub's download of an update has none.
const DOWNLOAD_STALLED: Duration = Duration::from_secs(30);
/// Far more than a build, which is about 200 MB zipped, so a broken host can't fill the disk.
const DOWNLOAD_LIMIT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// What a look at the Stable channel did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Updated {
    Downloaded(Version),
    /// The newest build here is Stable's, or newer.
    AlreadyHere(Version),
    /// Stable's is a build that didn't start where the one before it did.
    PassedOver(Version),
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Listing(#[from] ListingError),
    #[error(transparent)]
    Download(#[from] FetchError),
    #[error(transparent)]
    Unpack(#[from] UnpackError),
    #[error("couldn't write in {path}: {source}")]
    Folder { path: PathBuf, source: io::Error },
}

impl Builds {
    /// Makes sure there's a build to start, downloading Stable's when there's none, and asking nothing of Google
    /// otherwise.
    pub fn ensure(&self) -> Result<(), UpdateError> {
        if self.installed().map_err(self.in_folder())?.is_empty() {
            self.update()?;
        }
        Ok(())
    }

    /// Reads the listing, and downloads Stable's build when it's newer than every build here. The browser that runs
    /// goes on with its build, and the next start takes the new one. It blocks for as long as a download takes, and a
    /// second look waits for the first.
    pub fn update(&self) -> Result<Updated, UpdateError> {
        let offered = listing::stable(&self.source().listing, self.source().platform)?;
        let lock = FolderLock::take(self.dir()).map_err(self.in_folder())?;
        if self.wont_start(offered.version) {
            return Ok(Updated::PassedOver(offered.version));
        }
        let newest = self.installed().map_err(self.in_folder())?.first().map(Build::version);
        if let Some(newest) = newest.filter(|newest| *newest >= offered.version) {
            return Ok(Updated::AlreadyHere(newest));
        }
        info!(name: "browser.downloading", version = %offered.version, "Downloading Chrome for Testing");
        let named = |end: &str| lock.dir().join(format!("{}{end}", offered.version));
        let (archive, unpacking) = (named(".zip"), named(".unpacking"));
        Fetcher::for_big_files(DOWNLOAD_STALLED).unverified_file(&offered.url, &archive, DOWNLOAD_LIMIT_BYTES)?;
        removed(&unpacking).map_err(self.in_folder())?;
        let unpacked = unpack(&archive, &unpacking);
        removed(&archive).map_err(self.in_folder())?;
        if let Err(e) = unpacked {
            removed(&unpacking).map_err(self.in_folder())?;
            return Err(e.into());
        }
        fs::rename(&unpacking, named("")).map_err(self.in_folder())?;
        info!(name: "browser.downloaded", version = %offered.version, "Downloaded Chrome for Testing");
        Ok(Updated::Downloaded(offered.version))
    }

    fn in_folder(&self) -> impl FnOnce(io::Error) -> UpdateError + '_ {
        |source| UpdateError::Folder { path: self.dir().to_path_buf(), source }
    }
}
