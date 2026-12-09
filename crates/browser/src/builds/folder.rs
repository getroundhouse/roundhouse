use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io};

use fetching::FolderLock;

use crate::{GOOGLES_LISTING, Platform, Version};

/// How many builds are kept: the newest that may start, and the one before it, to go back to, which a start tries
/// when the newest won't.
pub(crate) const KEPT: usize = 2;
const WONT_START: &str = ".wont-start";
const USER_AGENT: &str = "user-agent";
/// What a download or an unpacking stopped partway leaves, by the ends of their names.
const LEFTOVERS: [&str; 3] = [".zip", ".zip.part", ".unpacking"];

/// Where builds come from: a listing of the Stable channel, and the platform to read in it.
#[derive(Clone, Debug)]
pub struct Source {
    pub listing: String,
    pub platform: Platform,
}

impl Source {
    /// Google's listing, for this machine's platform. `None` where Chrome for Testing has no build.
    pub fn googles() -> Option<Self> {
        Some(Self { listing: GOOGLES_LISTING.to_string(), platform: Platform::of_this_machine()? })
    }
}

/// The builds in one folder, of which one browser runs at a time.
#[derive(Clone, Debug)]
pub struct Builds {
    dir: PathBuf,
    source: Source,
}

/// A build unpacked whole.
#[derive(Clone, Debug)]
pub struct Build {
    version: Version,
    dir: PathBuf,
    platform: Platform,
}

impl Builds {
    pub fn new(dir: PathBuf, source: Source) -> Self {
        Self { dir, source }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn source(&self) -> &Source {
        &self.source
    }

    /// The builds that may start, newest first: each unpacked whole, but for one that didn't start where an older one
    /// did.
    pub fn installed(&self) -> io::Result<Vec<Build>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut builds = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Some(version) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else { continue };
            if entry.file_type()?.is_dir() && !self.wont_start(version) {
                builds.push(Build { version, dir: entry.path(), platform: self.source.platform });
            }
        }
        builds.sort_by_key(|build| Reverse(build.version));
        Ok(builds)
    }

    pub(crate) fn wont_start(&self, version: Version) -> bool {
        self.dir.join(format!("{version}{WONT_START}")).exists()
    }

    /// Marks a build that didn't start where an older one did, so it's neither started nor downloaded again, and
    /// removes it.
    pub(crate) fn mark_wont_start(&self, build: &Build) -> io::Result<()> {
        fs::write(self.dir.join(format!("{}{WONT_START}", build.version)), "")?;
        fs::remove_dir_all(&build.dir)
    }

    /// Removes the builds older than the [`KEPT`] newest that may start, a mark older than all of those, and what a
    /// download stopped partway left. It's for when no browser runs, since one that does may run an older build than
    /// those: as one starts, and after a download. It does nothing while a download is under way.
    pub fn tidy(&self) -> io::Result<()> {
        let Some(_lock) = FolderLock::try_take(&self.dir)? else { return Ok(()) };
        let builds = self.installed()?;
        let kept = &builds[..builds.len().min(KEPT)];
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            let path = entry.path();
            if let Ok(version) = name.parse::<Version>() {
                if kept.iter().all(|build| build.version != version) {
                    // Named as what an unpacking left first, so a removal stopped partway leaves no half a build.
                    let leftover = self.dir.join(format!("{name}.unpacking"));
                    removed(&leftover)?;
                    fs::rename(&path, &leftover)?;
                    removed(&leftover)?;
                }
            } else if let Some(version) = name.strip_suffix(WONT_START).and_then(|stem| stem.parse::<Version>().ok()) {
                if kept.last().is_some_and(|oldest| version < oldest.version) {
                    fs::remove_file(&path)?;
                }
            } else if LEFTOVERS
                .iter()
                .any(|end| name.strip_suffix(end).is_some_and(|stem| stem.parse::<Version>().is_ok()))
            {
                removed(&path)?;
            }
        }
        Ok(())
    }
}

impl Build {
    pub fn version(&self) -> Version {
        self.version
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn program(&self) -> PathBuf {
        self.dir.join(self.platform.program())
    }

    /// What the build's Chrome sends as its user agent when it isn't headless, once a start has asked it. One that
    /// can't be read is asked again.
    pub(crate) fn user_agent(&self) -> Option<String> {
        fs::read_to_string(self.dir.join(USER_AGENT)).ok().filter(|said| !said.is_empty())
    }

    pub(crate) fn keep_user_agent(&self, user_agent: &str) -> io::Result<()> {
        // Each write goes to a separate temporary file. Two browsers starting the same build at the same time both
        // write here, and with one shared file the second rename would find it gone.
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let write = WRITES.fetch_add(1, Ordering::Relaxed);
        let writing = self.dir.join(format!("{USER_AGENT}.{}.{write}.writing", std::process::id()));
        fs::write(&writing, user_agent)?;
        fs::rename(writing, self.dir.join(USER_AGENT))
    }
}

/// Nothing there is fine.
pub(super) fn removed(path: &Path) -> io::Result<()> {
    let removing = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    match removing {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        removing => removing,
    }
}
