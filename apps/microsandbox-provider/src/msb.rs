//! The `msb` that runs the VMs and the `libkrunfw` beside it, which the provider fetches from microsandbox's own
//! release, so a hub's machine needs neither installed, as `docs/decisions/provider-fetches-msb.md` says.

use std::fs::File;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fetching::{Expected, Fetched, Fetcher, FolderLock};
use protocol::checksum::Sha256;
use providers::ProviderError;
use tokio::sync::OnceCell;
use tracing::{info, warn};

/// Where microsandbox publishes each release's files, under the release's tag.
const RELEASES: &str = "https://github.com/superradcompany/microsandbox/releases/download";

/// One of the archives a release of microsandbox has, each of which holds a pair.
struct Released {
    os: &'static str,
    arch: &'static str,
    file: &'static str,
    /// The release with the library's version, as `Cargo.toml` names it, since the library refuses an `msb` newer than
    /// itself, as `docs/reference/microsandbox.md` says. Renovate moves each tag and the checksum under it with the
    /// library, as `.github/renovate.json5` says.
    tag: &'static str,
    sha256: &'static str,
}

const ARCHIVES: [Released; 3] = [
    Released {
        os: "macos",
        arch: "aarch64",
        file: "microsandbox-darwin-aarch64.tar.gz",
        tag: "v0.8.4",
        sha256: "2fb3b4ef8f7b5564f9558f2e93a647f3aee23ed20eb63558717bd0509ee8f569",
    },
    Released {
        os: "linux",
        arch: "x86_64",
        file: "microsandbox-linux-x86_64.tar.gz",
        tag: "v0.8.4",
        sha256: "1061fdaff3012ce365ba9bbaf2efeb065d2f0eb9666e4e91253412f9b18533c0",
    },
    Released {
        os: "linux",
        arch: "aarch64",
        file: "microsandbox-linux-aarch64.tar.gz",
        tag: "v0.8.4",
        sha256: "f5fde4a34c49e47aa4261787aab103fcb091023eec2c8992afb1bf8f36918472",
    },
];

/// Several times the length of any pair's archive, so a host that says one is longer is refused before it's fetched.
const AT_MOST_BYTES: u64 = 256 * 1024 * 1024;

/// The folder in microsandbox's home that holds each version's pair, in a folder named for the version. It's apart
/// from the `msb` a person's own install keeps in that home, which stays theirs.
const KEPT_IN: &str = "roundhouse";

const MSB: &str = "msb";

/// A fetch goes on for as long as each read comes within this.
const STALLED: Duration = Duration::from_secs(30);

pub(crate) struct Pair {
    url: String,
    sha256: [u8; 32],
    version: &'static str,
    kept: PathBuf,
    here: OnceCell<()>,
}

impl Pair {
    /// The pair microsandbox released for this machine, kept in microsandbox's home. `None` where it released none.
    pub(crate) fn released() -> Option<Self> {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let archive = ARCHIVES.iter().find(|archive| (archive.os, archive.arch) == (os, arch))?;
        let sha256 = archive.sha256.parse::<Sha256>().ok()?.bytes();
        let version = archive.tag.strip_prefix('v')?;
        let kept = microsandbox::config::GlobalConfig::default().home().join(KEPT_IN);
        Some(Self::new(format!("{RELEASES}/{}/{}", archive.tag, archive.file), sha256, version, kept))
    }

    fn new(url: String, sha256: [u8; 32], version: &'static str, kept: PathBuf) -> Self {
        Self { url, sha256, version, kept, here: OnceCell::new() }
    }

    /// Where `msb` is once the pair is here, with its `libkrunfw` beside it, where the library looks for it.
    pub(crate) fn msb(&self) -> PathBuf {
        self.kept.join(self.version).join(MSB)
    }

    /// Waits until the pair is here, fetching it unless it's kept already. A fetch that failed is tried again by the
    /// next to wait.
    pub(crate) async fn here(&self) -> Result<(), ProviderError> {
        let kept = || async {
            let (url, sha256, version, kept) = (self.url.clone(), self.sha256, self.version, self.kept.clone());
            let fetching = tokio::task::spawn_blocking(move || fetch(&url, sha256, version, &kept));
            fetching.await.map_err(io::Error::other).flatten()
        };
        let here = self.here.get_or_try_init(kept).await;
        here.map_err(|e| ProviderError::io(format!("fetching msb and libkrunfw from {}", self.url), e))?;
        Ok(())
    }
}

/// Leaves `version`'s pair in `kept`, in a folder named for the version, and no other version's.
fn fetch(url: &str, sha256: [u8; 32], version: &str, kept: &Path) -> io::Result<()> {
    private_files::create_dir_all(kept)?;
    // Two of a hub's providers can be this one, and each looks for the pair.
    let lock = FolderLock::take(kept)?;
    let folder = kept.join(version);
    if folder.join(MSB).is_file() {
        return Ok(());
    }
    info!(name: "msb.fetching", version, url, "Fetching msb and libkrunfw");
    let fetcher = Fetcher::for_big_files(STALLED);
    let expected = Expected { size_bytes: size(&fetcher, url)?, sha256 };
    let archive = PathBuf::from(format!("{version}.tar.gz"));
    let fetched = fetcher
        .checked_file(&lock, url, &archive, &expected, &mut |_| ControlFlow::Continue(()))
        .map_err(io::Error::other)?;
    // Nothing here says to stop.
    if fetched == Fetched::Stopped {
        return Err(io::Error::other("the fetch was stopped"));
    }
    let archive = kept.join(archive);
    let placed = place(&archive, &folder);
    let _ = std::fs::remove_file(archive);
    placed?;
    info!(name: "msb.fetched", version, "Fetched msb and libkrunfw");
    remove_others(kept, version);
    Ok(())
}

/// How long the archive is, as its host says, which is how much of it to fetch. What it holds is checked against the
/// checksum.
fn size(fetcher: &Fetcher, url: &str) -> io::Result<u64> {
    match fetcher.size(url).map_err(io::Error::other)? {
        Some(size_bytes) if size_bytes <= AT_MOST_BYTES => Ok(size_bytes),
        Some(size_bytes) => Err(io::Error::other(format!(
            "{url} is {size_bytes} bytes long, and a pair's archive is at most {AT_MOST_BYTES}"
        ))),
        None => Err(io::Error::other(format!("{url} doesn't say how long it is"))),
    }
}

/// Unpacks the archive beside `folder` and renames what came to it, so a folder that's there holds a whole pair.
fn place(archive: &Path, folder: &Path) -> io::Result<()> {
    let mut new = folder.as_os_str().to_owned();
    new.push(".new");
    let new = PathBuf::from(new);
    remove(&new)?;
    let placed = unpack(archive, &new).and_then(|()| remove(folder)).and_then(|()| std::fs::rename(&new, folder));
    if placed.is_err() {
        let _ = remove(&new);
    }
    placed
}

/// `into` is made afresh, and holds the archive's files, which are `msb` and its `libkrunfw`.
fn unpack(archive: &Path, into: &Path) -> io::Result<()> {
    private_files::create_dir_all(into)?;
    let mut entries = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
    let mut held = Vec::new();
    for entry in entries.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let name = path.file_name().filter(|name| path == Path::new(name) && entry.header().entry_type().is_file());
        let Some(name) = name else {
            return Err(io::Error::other(format!(
                "the archive holds {}, which isn't a file of a pair",
                path.display()
            )));
        };
        let mut options = if name == MSB { private_files::program_options() } else { private_files::file_options() };
        io::copy(&mut entry, &mut options.write(true).create_new(true).open(into.join(name))?)?;
        held.push(name.to_owned());
    }
    if held.len() == 2 && held.iter().any(|name| name == MSB) {
        return Ok(());
    }
    Err(io::Error::other(format!("the archive holds {held:?}, not msb and its libkrunfw")))
}

/// Removes the pairs of other versions, and what a fetch of one left. A VM that runs from one goes on with the files
/// it started from.
fn remove_others(kept: &Path, version: &str) {
    let Ok(entries) = std::fs::read_dir(kept) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == version || name == ".lock" {
            continue;
        }
        let path = entry.path();
        let removed = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        if let Err(e) = removed {
            warn!(name: "msb.older_kept", path = %path.display(), error = %e, "Couldn't remove an older msb");
        }
    }
}

fn remove(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use fetching::serving::{Reply, Server, serve};
    use flate2::write::GzEncoder;
    use providers::ProviderError;
    use ring::digest::{SHA256, digest};

    use super::*;

    const ARCHIVE: &str = "pair.tar.gz";
    const VERSION: &str = "1.2.3";

    /// An archive as microsandbox releases one, holding each of `files` by its name.
    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, holds) in files {
            let mut header = tar::Header::new_gnu();
            header.set_path(name).unwrap();
            header.set_entry_type(tar::EntryType::Regular);
            header.set_mode(0o755);
            header.set_size(holds.len() as u64);
            header.set_cksum();
            tar.append(&header, holds.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn a_pair() -> Vec<u8> {
        archive(&[(MSB, "runs the VMs"), ("libkrunfw.so.5", "a kernel")])
    }

    fn sha256(archive: &[u8]) -> [u8; 32] {
        digest(&SHA256, archive).as_ref().try_into().unwrap()
    }

    /// The pair whose archive has the checksum `pinned`, from a server whose replies for it are `replies`, kept in
    /// `kept`.
    fn pair_from(replies: Vec<Reply>, pinned: [u8; 32], kept: &Path) -> (Server, Pair) {
        let server = serve(vec![(ARCHIVE.to_owned(), replies)]).unwrap();
        let pair = Pair::new(format!("{}/{ARCHIVE}", server.base), pinned, VERSION, kept.to_owned());
        (server, pair)
    }

    /// Why the pair isn't here, which a provider's error keeps apart from what it was doing.
    fn why(refused: &ProviderError) -> String {
        match refused {
            ProviderError::Io { source, .. } => source.to_string(),
            other => other.to_string(),
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn every_archive_is_from_the_release_with_the_librarys_version() {
        let library = microsandbox::setup::InstallOptions::default().version;

        for archive in &ARCHIVES {
            assert_eq!(archive.tag.strip_prefix('v'), Some(library.as_str()), "{}", archive.file);
        }
    }

    #[test]
    fn every_archive_it_names_has_a_checksum_it_can_check() {
        for archive in &ARCHIVES {
            assert!(archive.sha256.parse::<Sha256>().is_ok(), "{}'s checksum is {}", archive.file, archive.sha256);
        }
    }

    #[tokio::test]
    async fn a_pair_that_isnt_here_is_fetched_and_only_it_is_kept() {
        let kept = tempfile::tempdir().unwrap();
        let (_server, pair) = pair_from(vec![Reply::file(a_pair())], sha256(&a_pair()), kept.path());

        pair.here().await.unwrap();

        assert_eq!(std::fs::read_to_string(pair.msb()).unwrap(), "runs the VMs");
        assert_eq!(names(&kept.path().join(VERSION)), ["libkrunfw.so.5", MSB]);
        assert_eq!(names(kept.path()), [".lock", VERSION]);
    }

    #[tokio::test]
    async fn the_msb_it_fetched_can_be_run_and_its_libkrunfw_cant() {
        use std::os::unix::fs::PermissionsExt as _;

        let kept = tempfile::tempdir().unwrap();
        let (_server, pair) = pair_from(vec![Reply::file(a_pair())], sha256(&a_pair()), kept.path());

        pair.here().await.unwrap();

        let mode =
            |name: &str| std::fs::metadata(pair.msb().with_file_name(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(MSB), mode("libkrunfw.so.5")), (0o700, 0o600));
    }

    #[tokio::test]
    async fn a_pair_thats_here_already_isnt_fetched_again() {
        let kept = tempfile::tempdir().unwrap();
        let (server, pair) = pair_from(vec![Reply::file(a_pair())], sha256(&a_pair()), kept.path());
        pair.here().await.unwrap();
        let asked = server.asked().len();
        let again = Pair::new(pair.url.clone(), pair.sha256, VERSION, kept.path().to_owned());

        again.here().await.unwrap();
        pair.here().await.unwrap();

        assert_eq!(server.asked().len(), asked);
    }

    #[tokio::test]
    async fn an_archive_that_isnt_the_one_pinned_is_refused_and_nothing_of_it_is_kept() {
        let kept = tempfile::tempdir().unwrap();
        let (_server, pair) = pair_from(vec![Reply::file(a_pair())], [0; 32], kept.path());

        let refused = why(&pair.here().await.unwrap_err());

        assert!(refused.contains("isn't the file it should be"), "{refused}");
        assert_eq!(names(kept.path()), [".lock"]);
    }

    #[tokio::test]
    async fn an_archive_its_host_says_is_far_too_long_isnt_fetched() {
        let kept = tempfile::tempdir().unwrap();
        let too_long = usize::try_from(AT_MOST_BYTES).unwrap() + 1;
        let (server, pair) = pair_from(vec![Reply::cut_off(a_pair(), too_long)], sha256(&a_pair()), kept.path());

        let refused = why(&pair.here().await.unwrap_err());

        assert!(refused.contains("a pair's archive is at most"), "{refused}");
        assert_eq!(server.asked().len(), 1);
    }

    #[tokio::test]
    async fn an_archive_that_holds_more_than_a_pair_is_refused() {
        let kept = tempfile::tempdir().unwrap();
        let more = archive(&[(MSB, "runs the VMs"), ("libkrunfw.so.5", "a kernel"), ("extra", "")]);
        let (_server, pair) = pair_from(vec![Reply::file(more.clone())], sha256(&more), kept.path());

        let refused = why(&pair.here().await.unwrap_err());

        assert!(refused.contains("not msb and its libkrunfw"), "{refused}");
        assert_eq!(names(kept.path()), [".lock"]);
    }

    #[tokio::test]
    async fn a_fetch_that_failed_is_tried_again_by_the_next_to_wait() {
        let kept = tempfile::tempdir().unwrap();
        let replies = vec![Reply::page_with("500 Internal Server Error", ""), Reply::file(a_pair())];
        let (_server, pair) = pair_from(replies, sha256(&a_pair()), kept.path());

        let failed = pair.here().await;
        let fetched = pair.here().await;

        assert!(failed.is_err());
        fetched.unwrap();
        assert!(pair.msb().is_file());
    }

    #[tokio::test]
    async fn another_versions_pair_is_removed_once_this_ones_is_here() {
        let kept = tempfile::tempdir().unwrap();
        std::fs::create_dir(kept.path().join("0.1.0")).unwrap();
        std::fs::write(kept.path().join("0.1.0").join(MSB), "an older one").unwrap();
        std::fs::write(kept.path().join("0.1.0.tar.gz.part"), "half of it").unwrap();
        let (_server, pair) = pair_from(vec![Reply::file(a_pair())], sha256(&a_pair()), kept.path());

        pair.here().await.unwrap();

        assert_eq!(names(kept.path()), [".lock", VERSION]);
    }
}
