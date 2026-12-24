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
use update_feed::{
    BadChecksum, BadProviders, BadVersion, Document, Layout, ProviderChannels, Providers, PublishedProvider,
    names_a_file,
};

use super::ProviderChannel;
use crate::published_workers::ReleasedHubs;
use crate::store::StoreError;

/// Less than a read of the update feed has, since a provider's first workspace waits on it where the hub is offline.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Each channel lists at most one release per provider protocol version.
const LIST_LIMIT_BYTES: u64 = 1024 * 1024;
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
    #[error("couldn't read the hub's update channel")]
    Settings(#[source] Box<StoreError>),
    #[error("This hub doesn't recognize its saved update channel")]
    UnknownChannel,
    #[error("couldn't read the provider channels: {why}")]
    Unread { why: Box<FetchError> },
    #[error(transparent)]
    Unexpected(#[from] update_feed::UnexpectedFile),
    #[error("couldn't verify the provider channels at {url}: {why}")]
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
#[derive(Clone)]
pub(crate) struct PublishedProviders {
    /// With this hub's target. `None` where no hub is published, as on Windows.
    list: Option<(ReleasedHubs, &'static str)>,
    dir: PathBuf,
    channel: ProviderChannel,
}

impl PublishedProviders {
    pub(crate) fn new(
        released: ReleasedHubs,
        target: Option<&'static str>,
        dir: PathBuf,
        channel: ProviderChannel,
    ) -> Self {
        Self { list: target.map(|target| (released, target)), dir, channel }
    }

    /// Fetch the newest build for this exact protocol, or use a compatible copy kept offline.
    pub(crate) async fn program(&self, name: &str, protocol: u32) -> Result<PathBuf, NoProvider> {
        let (providers, name) = (self.clone(), name.to_owned());
        let (_opening, lookup) = Lookup::start();
        tokio::task::spawn_blocking(move || look(&providers, &name, protocol, &lookup)).await?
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

fn look(providers: &PublishedProviders, name: &str, protocol: u32, lookup: &Lookup) -> Result<PathBuf, NoProvider> {
    // It's part of a path in the hub's data directory.
    if !names_a_file(name) {
        return Err(NoProvider::Name(name.to_owned()));
    }
    let dir = &providers.dir;
    let program = dir.join(name).join(program_name(name));
    match fetch(providers, name, protocol, lookup) {
        Ok(()) => Ok(program),
        Err(why) if !lookup.ended_within(Duration::ZERO) && program.is_file() => {
            // Goes at provider protocol 3. Provider 1 has always accepted an offline executable alone.
            // Provider 2 requires its listing before launch and checks the profile on the pipes.
            if protocol != 1 {
                let cached = cached_listing(&dir.join(name));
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

fn cached_listing(folder: &Path) -> Option<PublishedProvider> {
    serde_json::from_slice(&std::fs::read(folder.join(LISTED)).ok()?).ok()
}

/// As `cargo rh build` names a provider's program.
fn program_name(name: &str) -> String {
    format!("roundhouse-{name}{}", std::env::consts::EXE_SUFFIX)
}

fn fetch(providers: &PublishedProviders, name: &str, protocol: u32, lookup: &Lookup) -> Result<(), NoProvider> {
    let (released, target) = providers.list.as_ref().ok_or(NoProvider::NoPlatform)?;
    let channel = providers.channel.current()?;
    let layout = released.sources.target(target);
    let url = layout.provider_channels(name);
    let document = Document::read(&Fetcher::new(LIST_TIMEOUT), &url, LIST_LIMIT_BYTES)
        .map_err(|why| NoProvider::Unread { why: Box::new(why) })?;
    let channels = ProviderChannels::read(&document.bytes, &document.signature, &released.key, name, target)
        .map_err(|why| NoProvider::Refused { url, why })?;
    install(channels.on(channel), &layout, &providers.dir, name, protocol, lookup)
}

/// Only entries from the verified list can replace the installed program.
pub(super) fn install(
    providers: &Providers,
    layout: &Layout<'_>,
    dir: &Path,
    name: &str,
    protocol: u32,
    lookup: &Lookup,
) -> Result<(), NoProvider> {
    let Some(provider) = providers.newest(name, Versions::only(protocol))? else {
        return Err(NoProvider::NotListed { url: layout.provider_channels(name), name: name.to_owned(), protocol });
    };
    let from = layout.provider(name, &provider.version, &provider.archive.file_name)?;
    let expected = Expected { size_bytes: provider.archive.size, sha256: provider.archive.sha256_bytes()? };
    let unkept = |why: io::Error| NoProvider::Unkept { name: name.to_owned(), dir: dir.to_owned(), why };
    private_files::create_dir_all(dir).map_err(unkept)?;
    // Two entries can name one provider, and each looks for it.
    let lock = FolderLock::take(dir).map_err(unkept)?;
    let folder = dir.join(name);
    if folder.join(program_name(name)).is_file()
        && cached_listing(&folder).is_some_and(|kept| &kept == provider || kept.newer_than(provider))
    {
        return Ok(());
    }
    let said = serde_json::to_vec(provider).map_err(|why| unkept(why.into()))?;
    let archive = PathBuf::from(format!("{name}.tar.gz"));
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
