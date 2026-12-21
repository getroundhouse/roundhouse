use std::path::Path;

use fetching::serving::{NOWHERE, Reply, Server, serve};
use flate2::write::GzEncoder;
use protocol::checksum::Sha256;
use protocol::provider::PROVIDER_PROTOCOL_VERSION;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::{Archive, Providers, PublishedProvider, UpdateFeedKey};

use super::keeping::{NoProvider, PublishedProviders};
use crate::published_workers::ReleasedHubs;

const CHANNEL: &str = "linux-arm64";
const LIST: &str = "providers.linux-arm64.json";

/// Releases nothing can be read from, since a connection there is refused.
pub(crate) fn nowhere() -> ReleasedHubs {
    ReleasedHubs { sources: update_feed::Sources::flat(NOWHERE), key: update_feed::KEY }
}

/// A stand-in for a provider, which only a Unix runs: asked to describe itself it says `says`, and asked anything else
/// it does as `serves`, a line of shell.
#[cfg(unix)]
pub(crate) fn stand_in(says: &str, serves: &str) -> String {
    format!("#!/bin/sh\nif [ \"$1\" = describe ]; then echo '{says}'; exit; fi\n{serves}\n")
}

fn program(name: &str) -> String {
    format!("roundhouse-{name}{}", std::env::consts::EXE_SUFFIX)
}

/// As `cargo rh package` makes a provider's archive, which holds its program alone.
fn archive(path: &str, holds: &[u8]) -> Vec<u8> {
    // Keep the gzip framing without spending the test compressing a whole executable.
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), flate2::Compression::none()));
    let mut header = tar::Header::new_gnu();
    header.set_path(path).unwrap();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o755);
    header.set_size(holds.len() as u64);
    header.set_cksum();
    tar.append(&header, holds).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

/// What a platform has published: a list signed with a key made here, and each provider's archive beside it.
pub(crate) struct Publishing {
    pair: Ed25519KeyPair,
    listed: Vec<PublishedProvider>,
    served: Vec<(String, Vec<Reply>)>,
}

impl Publishing {
    pub(crate) fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Self { pair: Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap(), listed: Vec::new(), served: Vec::new() }
    }

    /// Lists `version`'s provider called `name`, which speaks `provider_version`, and serves an archive holding
    /// `holds` as its program.
    pub(crate) fn provider(self, name: &str, version: &str, provider_version: u32, holds: &str) -> Self {
        let held = archive(&program(name), holds.as_bytes());
        self.listing(name, version, provider_version, &held, held.clone())
    }

    /// Resume a complete archive. Only the signed list goes over the loopback connection.
    pub(crate) fn downloaded(self, dir: &Path, name: &str, version: &str, binary: &[u8]) -> Self {
        let held = archive(&program(name), binary);
        std::fs::write(dir.join(format!("{name}.tar.gz.part")), &held).unwrap();
        self.listing(name, version, 2, &held, Vec::new())
    }

    /// Lists a provider as its archive `listed`, and serves `served` under the archive's name.
    fn listing(mut self, name: &str, version: &str, provider_version: u32, listed: &[u8], served: Vec<u8>) -> Self {
        let file_name = format!("Roundhouse-{version}-{CHANNEL}-provider-{name}.tar.gz");
        let sha256: [u8; 32] = digest(&SHA256, listed).as_ref().try_into().unwrap();
        let sha256 = Sha256::from(sha256).to_string();
        let archive = Archive { file_name: file_name.clone(), size: listed.len() as u64, sha256 };
        self.listed.push(PublishedProvider { name: name.into(), version: version.into(), provider_version, archive });
        self.served.push((file_name, vec![Reply::file(served)]));
        self
    }

    fn key(&self) -> UpdateFeedKey {
        UpdateFeedKey(self.pair.public_key().as_ref().try_into().unwrap())
    }

    /// Serves the list, with `signature` in the place of the key's.
    fn serve_signed(mut self, signature: Option<Vec<u8>>) -> (Server, ReleasedHubs) {
        let list = Providers { listed: self.listed.clone() }.to_json().unwrap();
        let signature = signature.unwrap_or_else(|| self.pair.sign(&list).as_ref().to_vec());
        self.served.push((LIST.to_owned(), vec![Reply::file(list)]));
        self.served.push((format!("{LIST}.sig"), vec![Reply::file(signature)]));
        let key = self.key();
        let server = serve(self.served).unwrap();
        let released = ReleasedHubs { sources: update_feed::Sources::flat(&server.base), key };
        (server, released)
    }

    pub(crate) fn serve(self) -> (Server, ReleasedHubs) {
        self.serve_signed(None)
    }
}

pub(crate) fn kept_in(released: ReleasedHubs, dir: &Path) -> PublishedProviders {
    PublishedProviders::new(released, Some(CHANNEL), dir.to_owned())
}

/// Resume a complete download. Selection, checksum verification and installation all run offline.
pub(crate) fn install_two(dir: &Path, binary: impl AsRef<[u8]>) {
    let name = "microsandbox";
    std::fs::create_dir_all(dir).unwrap();
    let published = Publishing::new()
        .provider(name, "0.1.8", 1, "older protocol")
        .provider(name, "0.1.9", 3, "newer protocol")
        .downloaded(dir, name, "0.1.7", binary.as_ref());
    let key = published.key();
    let list = Providers { listed: published.listed }.to_json().unwrap();
    let signature = published.pair.sign(&list);
    let verified = Providers::read(&list, signature.as_ref(), &key).unwrap();
    let (_opening, lookup) = super::keeping::Lookup::start();
    super::keeping::install(&verified, &update_feed::Layout::Flat("offline".into()), LIST, dir, name, 2, &lookup)
        .unwrap();
}

#[tokio::test]
async fn only_provider_one_can_launch_offline_without_a_matching_listing() {
    let dir = tempfile::tempdir().unwrap();
    let vm = dir.path().join("vm");
    std::fs::create_dir(&vm).unwrap();
    let executable = vm.join(program("vm"));
    std::fs::write(&executable, "kept").unwrap();
    let offline = PublishedProviders::new(nowhere(), None, dir.path().to_owned());
    let incompatible = || async {
        let result = offline.program("vm", 2).await;
        assert!(matches!(result, Err(NoProvider::Incompatible { protocol: 2, .. })), "{result:?}");
    };
    incompatible().await;
    assert_eq!(offline.program("vm", 1).await.unwrap(), executable);
    let listing = vm.join("listed.json");
    std::fs::write(&listing, "{").unwrap();
    incompatible().await;
    for (name, protocol) in [("other", 2), ("vm", 1), ("vm", 3)] {
        let published = Publishing::new().provider(name, "0.1.7", protocol, "kept");
        std::fs::write(&listing, serde_json::to_vec(&published.listed[0]).unwrap()).unwrap();
        incompatible().await;
        if name == "vm" {
            assert_eq!(offline.program(name, protocol).await.unwrap(), executable);
        }
    }
}

#[cfg(unix)]
mod fetching_one {
    use std::path::PathBuf;

    use super::*;

    const OLDER: &str = "0.1.5";
    const NEWER: &str = "0.1.7";

    fn kept(dir: &Path, name: &str) -> PathBuf {
        dir.join(name).join(program(name))
    }

    fn archive_of(version: &str) -> String {
        format!("Roundhouse-{version}-{CHANNEL}-provider-vm.tar.gz")
    }

    fn says(version: &str) -> String {
        stand_in(version, "cat > /dev/null")
    }

    fn published() -> Publishing {
        Publishing::new()
            .provider("vm", OLDER, PROVIDER_PROTOCOL_VERSION, &says(OLDER))
            .provider("other", NEWER, PROVIDER_PROTOCOL_VERSION, &says("other"))
            .provider("vm", "0.1.9", PROVIDER_PROTOCOL_VERSION + 1, &says("0.1.9"))
    }

    #[tokio::test]
    async fn the_provider_channel_replaces_the_old_list_independently_of_app_updates() {
        let dir = tempfile::tempdir().unwrap();
        let channel = "channels/current/providers/linux-arm64.json";
        let archive = "providers/vm/0.1.5/linux-arm64/provider.tar.gz";
        let publishing = published();
        let list = Providers { listed: publishing.listed }.to_json().unwrap();
        let signature = publishing.pair.sign(&list).as_ref().to_vec();
        let (_, bytes) = publishing.served.into_iter().find(|(name, _)| *name == archive_of(OLDER)).unwrap();
        let missing = Reply::page_with("403 Forbidden", "");
        let current = serve(vec![
            (channel.into(), vec![missing.clone(), Reply::file(list), missing]),
            (format!("{channel}.sig"), vec![Reply::file(signature)]),
            (archive.into(), bytes),
        ])
        .unwrap();
        let (legacy, mut released) = Publishing { pair: publishing.pair, listed: vec![], served: vec![] }
            .provider("vm", "0.1.4", PROVIDER_PROTOCOL_VERSION, &says("0.1.4"))
            .serve();
        released.sources.current = Some(current.base.clone());
        let providers = kept_in(released, dir.path());

        let program = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        assert_eq!(std::fs::read_to_string(&program).unwrap(), says("0.1.4"));
        let old_requests = legacy.asked();
        let program = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        assert_eq!(std::fs::read_to_string(program).unwrap(), says(OLDER));
        assert_eq!(legacy.asked(), old_requests);
        assert_eq!(current.asked(), [channel.into(), channel.into(), format!("{channel}.sig"), archive.into()]);

        let program = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        assert_eq!(std::fs::read_to_string(program).unwrap(), says(OLDER), "the flat list cannot downgrade a provider");
        assert_eq!(legacy.asked().last().unwrap(), &format!("{LIST}.sig"));
    }

    #[tokio::test]
    async fn a_hub_fetches_the_newest_provider_it_can_speak_to_once_and_keeps_only_its_program() {
        let dir = tempfile::tempdir().unwrap();
        let (server, released) = published().serve();
        let providers = kept_in(released, dir.path());

        let first = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        let again = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();

        assert_eq!(first, kept(dir.path(), "vm"));
        assert_eq!(again, first);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), says(OLDER), "the one that speaks what the hub does");
        let looked = [LIST.to_owned(), format!("{LIST}.sig")];
        assert_eq!(server.asked(), [&looked[..], &[archive_of(OLDER)], &looked[..]].concat(), "the archive once");
        let mut left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, [".lock", "vm"], "neither the archive nor the folder it was unpacked into");
    }

    #[tokio::test]
    async fn a_newer_provider_takes_the_place_of_the_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (_older, released) = published().serve();
        kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        let newer = Publishing::new().provider("vm", NEWER, PROVIDER_PROTOCOL_VERSION, &says(NEWER));
        let (_newer, released) = newer.serve();

        let program = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();

        assert_eq!(std::fs::read_to_string(program).unwrap(), says(NEWER));
    }

    #[tokio::test]
    async fn a_hub_that_cant_get_the_newest_runs_the_provider_it_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (_server, released) = published().serve();
        let program = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        let wont_run = stand_in(NEWER, "").replace("exit;", "exit 1;");
        let broken = Publishing::new().provider("vm", NEWER, PROVIDER_PROTOCOL_VERSION, &wont_run);
        let (_broken, cant_run) = broken.serve();
        let (_unlisted, unlisted) = Publishing::new().serve();

        for released in [nowhere(), cant_run, unlisted] {
            let kept = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
            assert_eq!(kept, program);
            assert_eq!(std::fs::read_to_string(kept).unwrap(), says(OLDER));
        }
        let offline = PublishedProviders::new(nowhere(), None, dir.path().to_owned());
        assert_eq!(
            offline.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap(),
            program,
            "where no release publishes providers"
        );
    }

    #[tokio::test]
    async fn an_archive_that_isnt_the_one_listed_or_holds_no_program_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let held = archive(&program("vm"), says(OLDER).as_bytes());
        let another = archive(&program("vm"), says(NEWER).as_bytes());
        let swapped = Publishing::new().listing("vm", OLDER, PROVIDER_PROTOCOL_VERSION, &held, another);
        let (_swapped, released) = swapped.serve();
        let refused = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Unfetched { .. })), "{refused:?}");

        let misnamed = archive("somewhere/roundhouse-vm", says(OLDER).as_bytes());
        let empty = Publishing::new().listing("vm", OLDER, PROVIDER_PROTOCOL_VERSION, &misnamed, misnamed.clone());
        let (_empty, released) = empty.serve();
        let refused = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Unkept { .. })), "{refused:?}");
        assert!(!kept(dir.path(), "vm").exists());
    }
}

#[tokio::test]
async fn with_no_provider_kept_a_hub_that_cant_get_one_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (server, released) = Publishing::new().provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION + 1, "").serve();

    let unspoken = kept_in(released.clone(), dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unspoken, Err(NoProvider::NotListed { .. })), "{unspoken:?}");
    let unlisted = kept_in(released, dir.path()).program("other", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unlisted, Err(NoProvider::NotListed { .. })), "{unlisted:?}");
    assert!(!server.asked().iter().any(|asked| asked.ends_with(".tar.gz")), "no archive is fetched");

    let unread = kept_in(nowhere(), dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unread, Err(NoProvider::Unread { .. })), "{unread:?}");
    let nowhere_to_look =
        PublishedProviders::new(nowhere(), None, dir.path().to_owned()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(nowhere_to_look, Err(NoProvider::NoPlatform)), "{nowhere_to_look:?}");
}

#[tokio::test]
async fn a_list_another_key_signed_and_a_name_that_could_leave_the_folder_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let another = Publishing::new();
    let signature = another.pair.sign(b"another list").as_ref().to_vec();
    let (server, released) =
        Publishing::new().provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION, "").serve_signed(Some(signature));
    let providers = kept_in(released, dir.path());

    let unsigned = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unsigned, Err(NoProvider::Refused { .. })), "{unsigned:?}");
    let asked = server.asked().len();
    for name in ["../vm", "", "Vm", "vm/other"] {
        let refused = providers.program(name, PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Name(_))), "{name}: {refused:?}");
    }
    assert_eq!(server.asked().len(), asked, "nothing is read for a name that isn't one");
}
