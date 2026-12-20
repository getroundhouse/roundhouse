use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

use fetching::{Expected, Fetched, Fetcher, FolderLock};
use process::RunningFrom;
use protocol::model::AgentKind;

use super::install::{matches, unpack};
use super::release::{Package, Release, executable};

pub(super) struct Installed {
    pub program: PathBuf,
    _in_use: RunningFrom,
}

pub(super) fn install(root: &Path, agent: AgentKind, release: &Release, deadline: Instant) -> io::Result<Installed> {
    let package = release.here(agent)?;
    let parent = root.join(agent.as_str());
    let name = format!("{}-{}", release.version, &package.sha256.to_string()[..16]);
    let dir = parent.join(&name);
    private_files::create_dir_all(&dir)?;
    let lock = lock_until(&dir, deadline)?;
    let ready = dir.join("package");
    let marker = dir.join("in-use");
    private_files::file_options().write(true).create(true).truncate(false).open(&marker)?;
    if !matches(agent, package, &ready)? {
        let _claim = process::claim_unused(&marker)?
            .ok_or_else(|| io::Error::other("the installed package is damaged and another worker still uses it"))?;
        download(&lock, agent, package, &ready, deadline)?;
    }
    let installed = Installed { program: ready.join(executable(agent)), _in_use: RunningFrom::mark(&marker)? };
    drop(lock);
    prune(&parent, &dir, SystemTime::now());
    Ok(installed)
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "timed out preparing the CLI package")
}

#[expect(clippy::disallowed_methods, reason = "file locks have no timed wait, so retry until the install deadline")]
fn lock_until(dir: &Path, deadline: Instant) -> io::Result<FolderLock> {
    loop {
        if let Some(lock) = FolderLock::try_take(dir)? {
            return Ok(lock);
        }
        let left = deadline.checked_duration_since(Instant::now()).ok_or_else(timed_out)?;
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}

fn download(lock: &FolderLock, agent: AgentKind, package: &Package, ready: &Path, deadline: Instant) -> io::Result<()> {
    let file = Path::new("download");
    let downloaded = lock.dir().join(file);
    let stage = lock.dir().join("incoming");
    remove_if_present(&stage)?;
    let expected = Expected { size_bytes: package.size, sha256: package.sha256.bytes() };
    tracing::info!(name: "agent.downloading", agent = agent.as_str(), url = package.url, "Downloading an agent CLI");
    // The async caller can give up while this thread still holds the lock. Enforce the same deadline here.
    let left = deadline.checked_duration_since(Instant::now()).ok_or_else(timed_out)?;
    let mut progress = |_| if Instant::now() < deadline { ControlFlow::Continue(()) } else { ControlFlow::Break(()) };
    let fetched = Fetcher::for_big_files_within(Duration::from_secs(30), Some(left))
        .checked_file(lock, &package.url, file, &expected, &mut progress)
        .map_err(io::Error::other)?;
    if fetched == Fetched::Stopped {
        return Err(timed_out());
    }
    let result = unpack(agent, &downloaded, &stage);
    let _ = fs::remove_file(downloaded);
    result?;
    if !matches(agent, package, &stage)? {
        return Err(io::Error::other("the unpacked CLI doesn't match its release"));
    }
    remove_if_present(ready)?;
    fs::rename(stage, ready)
}

fn remove_if_present(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Keep a day's overlap for updates. Never delete a lock file or a package another worker could still launch.
pub(super) fn prune(parent: &Path, keep: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let dir = entry.path();
        let marker = dir.join("in-use");
        if dir == keep || !entry.file_type().is_ok_and(|kind| kind.is_dir()) || !marker.is_file() {
            continue;
        }
        let Ok(Some(_lock)) = FolderLock::try_take(&dir) else { continue };
        let Ok(Some(_claim)) = process::claim_unused(&marker) else { continue };
        for name in ["package", "incoming", "download", "download.part"] {
            let path = dir.join(name);
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            let age = meta.modified().ok().and_then(|t| now.duration_since(t).ok());
            if age.is_some_and(|age| age >= Duration::from_hours(24)) {
                let _ = if meta.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
            }
        }
    }
}
