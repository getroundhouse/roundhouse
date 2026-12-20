use std::fs::File;
use std::io::{self, Write as _};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use fetching::{CheckError, Expected, FetchError, Fetched, Fetcher, FolderLock};
use protocol::client::error_chain;
use protocol::provider::HELLO_ANSWERED_WITHIN;
use protocol::versions::Versions;
use tokio::time::Instant;
use tracing::{info, warn};
use update_feed::{BadChecksum, BadProviders, BadVersion, Providers, PublishedProvider, names_a_file};

use crate::published_workers::ReleasedHubs;

/// Less than a read of the update feed has, since a provider's first workspace waits on it where the hub is offline.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Far past any list, which has a line for each provider and each version of the provider protocol.
const LIST_LIMIT_BYTES: u64 = 1024 * 1024;
const SIGNATURE_BYTES: u64 = 64;
/// How long a provider's download may stall.
const STALLED: Duration = Duration::from_secs(30);
/// What the list said of the provider kept, beside its program.
const LISTED: &str = "listed.json";

#[derive(Debug, thiserror::Error)]
pub(crate) enum NoProvider {
    #[error("{0:?} isn't a provider's name, which is lowercase words joined by hyphens")]
    Name(String),
    #[error("no release publishes providers for this kind of machine")]
    NoPlatform,
    #[error("couldn't read {url}, the list of published providers: {why}")]
    Unread { url: String, why: Box<FetchError> },
    #[error("{url} should list the published providers, and {why}")]
    Refused { url: String, why: BadProviders },
    #[error(transparent)]
    Version(#[from] BadVersion),
    #[error("{url} lists no {name} provider for provider protocol {protocol}")]
    NotListed { url: String, name: String, protocol: u32 },
    #[error("the cached program has no matching listing for {name} on provider protocol {protocol}: {why}")]
    Incompatible { name: String, protocol: u32, why: Box<NoProvider> },
    #[error(transparent)]
    Checksum(#[from] BadChecksum),
    #[error("couldn't fetch the {name} provider: {why}")]
    Unfetched { name: String, why: Box<CheckError> },
    #[error("couldn't keep the {name} provider in {}: {why}", .dir.display())]
    Unkept { name: String, dir: PathBuf, why: io::Error },
    #[error("fetching the {0} provider stopped")]
    FetchStopped(String),
    #[error("looking for the provider stopped: {0}")]
    Stopped(#[from] tokio::task::JoinError),
}

/// Where a platform's providers are published, and where this hub keeps the ones it runs.
pub(crate) struct PublishedProviders {
    /// With the channel of this hub's platform. `None` where no hub is published, as on Windows.
    list: Option<(ReleasedHubs, &'static str)>,
    dir: PathBuf,
}

impl PublishedProviders {
    pub(crate) fn new(released: ReleasedHubs, channel: Option<&'static str>, dir: PathBuf) -> Self {
        Self { list: channel.map(|channel| (released, channel)), dir }
    }

    /// Fetch the newest build for this exact protocol, or use a compatible copy kept offline.
    pub(crate) async fn program(&self, name: &str, protocol: u32) -> Result<PathBuf, NoProvider> {
        let (list, dir, name) = (self.list.clone(), self.dir.clone(), name.to_owned());
        let (_opening, lookup) = Lookup::start();
        tokio::task::spawn_blocking(move || look(list.as_ref(), &dir, &name, protocol, &lookup)).await?
    }
}

/// Dropping the async lookup on shutdown or a client deadline wakes the blocking installer.
pub(super) struct Lookup(mpsc::Receiver<()>);

impl Lookup {
    pub(super) fn start() -> (mpsc::Sender<()>, Self) {
        let (opening, abandoned) = mpsc::channel();
        (opening, Self(abandoned))
    }

    fn ended_within(&self, pause: Duration) -> bool {
        self.0.recv_timeout(pause) != Err(RecvTimeoutError::Timeout)
    }
}

fn look(
    list: Option<&(ReleasedHubs, &'static str)>,
    dir: &Path,
    name: &str,
    protocol: u32,
    lookup: &Lookup,
) -> Result<PathBuf, NoProvider> {
    // It's part of a path in the hub's data directory.
    if !names_a_file(name) {
        return Err(NoProvider::Name(name.to_owned()));
    }
    let program = dir.join(name).join(program_name(name));
    let newest = match list {
        Some((released, channel)) => fetch(released, channel, dir, name, protocol, lookup),
        None => Err(NoProvider::NoPlatform),
    };
    match newest {
        Ok(()) => Ok(program),
        Err(why) if !lookup.ended_within(Duration::ZERO) && program.is_file() => {
            // Goes at provider protocol 3. Provider 1 has always accepted an offline executable alone.
            // Provider 2 requires its listing before launch and checks the profile on the pipes.
            if protocol != 1 {
                let cached = std::fs::read(dir.join(name).join(LISTED))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<PublishedProvider>(&bytes).ok());
                if !cached.is_some_and(|entry| entry.name == name && entry.provider_version == protocol) {
                    return Err(NoProvider::Incompatible { name: name.to_owned(), protocol, why: Box::new(why) });
                }
            }
            warn!(
                name: "provider.kept",
                provider = name,
                error = error_chain(&why),
                "Running the provider this hub has, since it couldn't get the newest"
            );
            Ok(program)
        }
        Err(why) => Err(why),
    }
}

/// As `tools/build.sh` names a provider's program.
fn program_name(name: &str) -> String {
    format!("roundhouse-{name}{}", std::env::consts::EXE_SUFFIX)
}

/// Leaves the newest provider called `name` that this hub can speak to in `dir`, fetching it unless it's the one kept.
fn fetch(
    released: &ReleasedHubs,
    channel: &str,
    dir: &Path,
    name: &str,
    protocol: u32,
    lookup: &Lookup,
) -> Result<(), NoProvider> {
    let base = released.base.trim_end_matches('/');
    let url = format!("{base}/{}", Providers::name(channel));
    let providers = read(released, &url)?;
    install(&providers, base, &url, dir, name, protocol, lookup)
}

/// Only entries from the verified list can replace the installed program.
pub(super) fn install(
    providers: &Providers,
    base: &str,
    url: &str,
    dir: &Path,
    name: &str,
    protocol: u32,
    lookup: &Lookup,
) -> Result<(), NoProvider> {
    let Some(provider) = providers.newest(name, Versions::only(protocol))? else {
        return Err(NoProvider::NotListed { url: url.to_owned(), name: name.to_owned(), protocol });
    };
    let expected = Expected { size_bytes: provider.archive.size, sha256: provider.archive.sha256_bytes()? };
    let unkept = |why: io::Error| NoProvider::Unkept { name: name.to_owned(), dir: dir.to_owned(), why };
    private_files::create_dir_all(dir).map_err(unkept)?;
    // Two entries can name one provider, and each looks for it.
    let lock = FolderLock::take(dir).map_err(unkept)?;
    let said = serde_json::to_vec(provider).map_err(|why| unkept(why.into()))?;
    let folder = dir.join(name);
    if std::fs::read(folder.join(LISTED)).is_ok_and(|kept| kept == said) && folder.join(program_name(name)).is_file() {
        return Ok(());
    }
    let archive = PathBuf::from(format!("{name}.tar.gz"));
    let from = format!("{base}/{}", provider.archive.file_name);
    let fetched = Fetcher::for_big_files(STALLED)
        .checked_file(&lock, &from, &archive, &expected, &mut |_| ControlFlow::Continue(()))
        .map_err(|why| NoProvider::Unfetched { name: name.to_owned(), why: Box::new(why) })?;
    // Nothing here says to stop.
    if fetched == Fetched::Stopped {
        return Err(NoProvider::FetchStopped(name.to_owned()));
    }
    let archive = dir.join(archive);
    let placed = place(&archive, dir, name, &said, lookup);
    let _ = std::fs::remove_file(archive);
    placed.map_err(unkept)?;
    info!(name: "provider.fetched", provider = name, version = provider.version, "Fetched a provider");
    Ok(())
}

/// Trusts a list only once its signature matches the feed's key.
fn read(released: &ReleasedHubs, url: &str) -> Result<Providers, NoProvider> {
    let fetcher = Fetcher::new(LIST_TIMEOUT);
    let (list, signature) = fetcher
        .bytes(url, LIST_LIMIT_BYTES)
        .and_then(|list| Ok((list, fetcher.bytes(&format!("{url}.sig"), SIGNATURE_BYTES)?)))
        .map_err(|why| NoProvider::Unread { url: url.to_owned(), why: Box::new(why) })?;
    Providers::read(&list, &signature, &released.key).map_err(|why| NoProvider::Refused { url: url.to_owned(), why })
}

/// Puts the provider in `archive` in the place of the one kept, with what the list said of it, once it runs here. A
/// provider that's running goes on running the program it started from.
fn place(archive: &Path, dir: &Path, name: &str, said: &[u8], lookup: &Lookup) -> io::Result<()> {
    let (new, folder, program) = (dir.join(format!("{name}.new")), dir.join(name), program_name(name));
    let placed = unpack(archive, &new, &program)
        .and_then(|()| describes_itself(&new.join(&program), lookup))
        .and_then(|()| private_files::file_options().write(true).create_new(true).open(new.join(LISTED)))
        .and_then(|mut listed| listed.write_all(said))
        .and_then(|()| remove(&folder))
        .and_then(|()| std::fs::rename(&new, &folder));
    if placed.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    placed
}

/// Only the exit status tells us whether the program runs here. The connection gets its declaration separately.
fn describes_itself(program: &Path, lookup: &Lookup) -> io::Result<()> {
    let mut command = Command::new(program);
    // The installer runs before the test hub can pass its isolated environment to the provider.
    #[cfg(test)]
    process::testing::WholeEnvironment::for_a_test(program.parent().unwrap()).given().apply(&mut command);
    command.arg("describe").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    process::without_window(&mut command);

    // Like hello, this needs only local startup. Tests can advance Tokio's clock. The blocking wait
    // uses real time so it still wakes after the runtime stops driving timers.
    let deadline = Instant::now() + HELLO_ANSWERED_WITHIN;
    let check = |pause| {
        let left = deadline.saturating_duration_since(Instant::now());
        if lookup.ended_within(left.min(pause)) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{} describe timed out", program.display())));
        }
        Ok(())
    };
    // Another process may still hold the newly unpacked program open for writing.
    let mut child = process::run_once_not_busy(|| {
        check(Duration::ZERO)?;
        command.spawn()
    })?;
    let error = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(io::Error::other(format!("{} describe: {status}", program.display()))),
            Err(error) => break error,
            Ok(None) => {
                // Check for exit promptly without spinning while we hold the providers folder lock.
                if let Err(error) = check(Duration::from_millis(10)) {
                    break error;
                }
            }
        }
    };
    // Reap a child that exited as we tried to kill it. Never wait indefinitely if the kill failed.
    if let Err(why) = child.kill()
        && child.try_wait()?.is_none()
    {
        return Err(why);
    }
    child.wait()?;
    Err(error)
}

fn remove(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

/// `into` is made afresh, and holds only the provider's program, whatever else the archive has.
fn unpack(archive: &Path, into: &Path, program: &str) -> io::Result<()> {
    remove(into)?;
    private_files::create_dir_all(into)?;
    let mut entries = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
    for entry in entries.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() && *entry.path()? == *Path::new(program) {
            let mut to = private_files::program_options().write(true).create_new(true).open(into.join(program))?;
            return io::copy(&mut entry, &mut to).map(drop);
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, format!("the archive holds no {program}")))
}
