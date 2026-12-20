//! Every file in the cache is from a pinned revision, so a run hears what the baseline's run heard.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, bail};
use fetching::{Expected, Fetched, Fetcher, FolderLock};
use models::ModelFile;

/// How long a read can take before a download is given up on.
const STALLED: Duration = Duration::from_secs(60);

/// Checked against its size and SHA-256 as a model's files are.
pub(crate) struct Pinned {
    pub(crate) url: &'static str,
    pub(crate) file: ModelFile,
}

/// The cache, held only by this run.
pub(crate) struct Cache {
    lock: FolderLock,
    fetcher: Fetcher,
}

impl Cache {
    /// The cache in `dir`, once no other run holds it.
    pub(crate) fn open(dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| format!("couldn't make {}", dir.display()))?;
        let lock = FolderLock::take(dir).with_context(|| format!("couldn't lock {}", dir.display()))?;
        Ok(Self { lock, fetcher: Fetcher::for_big_files(STALLED) })
    }

    pub(crate) fn dir(&self) -> &Path {
        self.lock.dir()
    }

    pub(crate) fn file(&self, pinned: &Pinned) -> anyhow::Result<PathBuf> {
        let Pinned { url, file } = pinned;
        let at = self.dir().join(file.path);
        if at.exists() {
            return Ok(at);
        }
        eprintln!("downloading {url} ({} MB)", file.size_bytes / 1_000_000);
        let expected = Expected { size_bytes: file.size_bytes, sha256: file.sha256 };
        let fetched = self
            .fetcher
            .checked_file(&self.lock, url, Path::new(file.path), &expected, &mut |_| ControlFlow::Continue(()));
        match fetched.with_context(|| format!("couldn't download {url}"))? {
            Fetched::Done => Ok(at),
            Fetched::Stopped => bail!("the download of {url} stopped"),
        }
    }

    pub(crate) fn range(&self, url: &str, start: u64, length: u64, path: &str) -> anyhow::Result<Vec<u8>> {
        let at = self.dir().join(path);
        if let Ok(bytes) = std::fs::read(&at) {
            return Ok(bytes);
        }
        let bytes = self.fetcher.range(url, start, length).with_context(|| format!("couldn't fetch from {url}"))?;
        if let Some(parent) = at.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("couldn't make {}", parent.display()))?;
        }
        // Written beside it and moved into place, so a run stopped as it writes leaves nothing half there.
        let part = at.with_extension("part");
        std::fs::write(&part, &bytes)
            .and_then(|()| std::fs::rename(&part, &at))
            .with_context(|| format!("couldn't keep {}", at.display()))?;
        Ok(bytes)
    }
}

/// The user's caches, where the system can clear it.
pub(crate) fn default_dir() -> anyhow::Result<PathBuf> {
    let caches = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA isn't set, so pass --cache")?)
    } else {
        let home = std::env::var_os("HOME").context("HOME isn't set, so pass --cache")?;
        Path::new(&home).join(if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" })
    };
    Ok(caches.join("roundhouse-speech-eval"))
}
