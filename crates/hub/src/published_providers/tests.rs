use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fetching::serving::{NOWHERE, Reply, Server, serve};
use flate2::write::GzEncoder;
use protocol::checksum::Sha256;
use protocol::provider::PROVIDER_PROTOCOL_VERSION;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use update_feed::{Archive, Channel, ProviderChannels, Providers, PublishedProvider, UpdateFeedKey};

use super::ProviderChannel;
use super::keeping::{NoProvider, PublishedProviders};
use crate::published_workers::ReleasedHubs;

const TARGET: &str = "linux-arm64";
const LIST: &str = "channels/providers/vm/linux-arm64.json";

/// Releases nothing can be read from, since a connection there is refused.
fn nowhere() -> ReleasedHubs {
    ReleasedHubs { sources: update_feed::Sources::new(NOWHERE), key: update_feed::KEY }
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

/// A signed provider list and the archives it names.
pub(crate) struct Publishing {
    pair: Ed25519KeyPair,
    lists: BTreeMap<String, ProviderChannels>,
    served: Vec<(String, Vec<Reply>)>,
}

impl Publishing {
    pub(crate) fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Self { pair: Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap(), lists: BTreeMap::new(), served: Vec::new() }
    }

    /// Lists `version`'s provider called `name`, which speaks `provider_version`, and serves an archive holding
    /// `holds` as its program.
    pub(crate) fn provider(self, name: &str, version: &str, provider_version: u32, holds: &str) -> Self {
        self.on(Channel::Stable, name, version, provider_version, holds)
    }

    fn on(self, channel: Channel, name: &str, version: &str, provider_version: u32, holds: &str) -> Self {
        let held = archive(&program(name), holds.as_bytes());
        self.listing(channel, name, version, provider_version, &held, held.clone())
    }

    /// Resume a complete archive. Only the signed list goes over the loopback connection.
    pub(crate) fn downloaded(self, dir: &Path, name: &str, version: &str, binary: &[u8]) -> Self {
        let held = archive(&program(name), binary);
        std::fs::write(dir.join(format!("{name}.tar.gz.part")), &held).unwrap();
        self.listing(Channel::Stable, name, version, 2, &held, Vec::new())
    }

    fn listing(
        mut self,
        channel: Channel,
        name: &str,
        version: &str,
        provider_version: u32,
        listed: &[u8],
        served: Vec<u8>,
    ) -> Self {
        let file_name = format!("Roundhouse-{version}-{TARGET}-provider-{name}.tar.gz");
        let sha256: [u8; 32] = digest(&SHA256, listed).as_ref().try_into().unwrap();
        let sha256 = Sha256::from(sha256).to_string();
        let archive = Archive { file_name, size: listed.len() as u64, sha256 };
        let channels = self.lists.entry(name.into()).or_insert_with(|| ProviderChannels {
            name: name.into(),
            target: TARGET.into(),
            stable: Providers::default(),
            edge: None,
        });
        let providers = match channel {
            Channel::Stable => &mut channels.stable,
            Channel::Edge => channels.edge.get_or_insert_default(),
        };
        providers.listed.push(PublishedProvider {
            name: name.into(),
            version: version.into(),
            provider_version,
            archive,
        });
        let path = format!("providers/{name}/{version}/{TARGET}/provider.tar.gz");
        self.served.push((path, vec![Reply::file(served)]));
        self
    }

    fn key(&self) -> UpdateFeedKey {
        UpdateFeedKey(self.pair.public_key().as_ref().try_into().unwrap())
    }

    pub(crate) fn serve(mut self) -> (Server, ReleasedHubs) {
        let key = self.key();
        for (name, channels) in self.lists {
            let path = format!("channels/providers/{name}/{TARGET}.json");
            let list = channels.to_json().unwrap();
            let signature = self.pair.sign(&list).as_ref().to_vec();
            self.served.push((format!("{path}.sig"), vec![Reply::file(signature)]));
            self.served.push((path, vec![Reply::file(list)]));
        }
        let server = serve(self.served).unwrap();
        let released = ReleasedHubs { sources: update_feed::Sources::new(&server.base), key };
        (server, released)
    }
}

pub(crate) fn kept_in(released: ReleasedHubs, dir: &Path) -> PublishedProviders {
    PublishedProviders::new(released, Some(TARGET), dir.to_owned(), ProviderChannel::Stable)
}

pub(crate) fn offline(dir: PathBuf) -> PublishedProviders {
    PublishedProviders::new(nowhere(), None, dir, ProviderChannel::Stable)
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
    let list = published.lists[name].to_json().unwrap();
    let signature = published.pair.sign(&list);
    let verified = ProviderChannels::read(&list, signature.as_ref(), &key, name, TARGET).unwrap();
    let (_opening, lookup) = super::keeping::Lookup::start();
    let sources = update_feed::Sources::new(NOWHERE);
    super::keeping::install(&verified.stable, &sources.target(TARGET), dir, name, 2, &lookup).unwrap();
}

#[tokio::test]
async fn only_provider_one_can_launch_offline_without_a_matching_listing() {
    let dir = tempfile::tempdir().unwrap();
    let vm = dir.path().join("vm");
    std::fs::create_dir(&vm).unwrap();
    let executable = vm.join(program("vm"));
    std::fs::write(&executable, "kept").unwrap();
    let offline = offline(dir.path().to_owned());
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
        std::fs::write(&listing, serde_json::to_vec(&published.lists[name].stable.listed[0]).unwrap()).unwrap();
        incompatible().await;
        if name == "vm" {
            assert_eq!(offline.program(name, protocol).await.unwrap(), executable);
        }
    }
}

#[cfg(unix)]
mod fetching_one {
    use super::*;

    const OLDER: &str = "0.1.5";
    const NEWER: &str = "0.1.7";

    fn kept(dir: &Path, name: &str) -> PathBuf {
        dir.join(name).join(program(name))
    }

    fn archive_of(version: &str) -> String {
        format!("providers/vm/{version}/{TARGET}/provider.tar.gz")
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
    async fn an_edge_service_fetches_the_compatible_stable_build_once_when_the_signer_offers_only_stable() {
        use protocol::client::HubStart;
        use protocol::client::updates::Channel as Saved;

        use crate::store::Preference;

        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(crate::store::tests::open_in(data.path()));
        let deadline = std::time::Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
        store.set_preference(deadline, || Ok(()), Preference::UpdateChannel(Saved::Edge)).unwrap().unwrap();
        let channel = ProviderChannel::for_hub(HubStart::AsService, &store, data.path());
        let (server, released) = published().serve();
        let providers = PublishedProviders::new(released, Some(TARGET), dir.path().to_owned(), channel);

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
    async fn a_newer_provider_replaces_the_one_kept_even_if_an_older_list_reappears() {
        let dir = tempfile::tempdir().unwrap();
        let (older, released) = published().serve();
        let first = kept_in(released, dir.path());
        first.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        let newer = Publishing::new().provider("vm", NEWER, PROVIDER_PROTOCOL_VERSION, &says(NEWER));
        let (_newer, released) = newer.serve();

        let program = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();

        assert_eq!(std::fs::read_to_string(&program).unwrap(), says(NEWER));
        first.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
        assert_eq!(std::fs::read_to_string(program).unwrap(), says(NEWER));
        assert_eq!(older.asked().last().unwrap(), &format!("{LIST}.sig"));
    }

    #[tokio::test]
    async fn switching_to_edge_upgrades_the_next_launch_and_switching_back_keeps_the_newer_provider() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let cache = dir.path().join("providers");
        let (server, released) =
            published().on(Channel::Edge, "vm", NEWER, PROVIDER_PROTOCOL_VERSION, &says(NEWER)).serve();
        let channel = ProviderChannel::Desktop(settings.clone());
        let providers = PublishedProviders::new(released, Some(TARGET), cache, channel);
        let launch = || async {
            let program = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await.unwrap();
            std::fs::read_to_string(program).unwrap()
        };

        assert_eq!(launch().await, says(OLDER));
        std::fs::write(&settings, r#"{"update_channel":"edge"}"#).unwrap();
        assert_eq!(launch().await, says(NEWER));
        std::fs::write(&settings, r#"{"update_channel":"stable"}"#).unwrap();
        assert_eq!(launch().await, says(NEWER));
        let looked = [LIST.to_owned(), format!("{LIST}.sig")];
        assert_eq!(
            server.asked(),
            [&looked[..], &[archive_of(OLDER)], &looked, &[archive_of(NEWER)], &looked].concat()
        );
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
        let offline = offline(dir.path().to_owned());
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
        let swapped =
            Publishing::new().listing(Channel::Stable, "vm", OLDER, PROVIDER_PROTOCOL_VERSION, &held, another);
        let (_swapped, released) = swapped.serve();
        let refused = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Unfetched { .. })), "{refused:?}");

        let misnamed = archive("somewhere/roundhouse-vm", says(OLDER).as_bytes());
        let empty = Publishing::new().listing(
            Channel::Stable,
            "vm",
            OLDER,
            PROVIDER_PROTOCOL_VERSION,
            &misnamed,
            misnamed.clone(),
        );
        let (_empty, released) = empty.serve();
        let refused = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Unkept { .. })), "{refused:?}");
        assert!(!kept(dir.path(), "vm").exists());
    }
}

#[tokio::test]
async fn with_no_provider_kept_a_hub_that_cant_get_one_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (server, released) = Publishing::new()
        .provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION + 1, "")
        .on(Channel::Edge, "vm", "0.1.6", PROVIDER_PROTOCOL_VERSION, "")
        .serve();

    let unspoken = kept_in(released.clone(), dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unspoken, Err(NoProvider::NotListed { .. })), "{unspoken:?}");
    let unlisted = kept_in(released, dir.path()).program("other", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unlisted, Err(NoProvider::Unread { .. })), "{unlisted:?}");
    assert_eq!(server.asked(), [LIST, &format!("{LIST}.sig"), "channels/providers/other/linux-arm64.json"]);

    let unread = kept_in(nowhere(), dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unread, Err(NoProvider::Unread { .. })), "{unread:?}");
    let nowhere_to_look = offline(dir.path().to_owned()).program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(nowhere_to_look, Err(NoProvider::NoPlatform)), "{nowhere_to_look:?}");
}

#[tokio::test]
async fn a_list_another_key_signed_and_a_name_that_could_leave_the_folder_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (server, mut released) = Publishing::new().provider("vm", "0.1.5", PROVIDER_PROTOCOL_VERSION, "").serve();
    released.key = Publishing::new().key();
    let providers = kept_in(released, dir.path());

    let unsigned = providers.program("vm", PROVIDER_PROTOCOL_VERSION).await;
    assert!(matches!(unsigned, Err(NoProvider::Refused { .. })), "{unsigned:?}");
    for name in ["../vm", "", "Vm", "vm/other"] {
        let refused = providers.program(name, PROVIDER_PROTOCOL_VERSION).await;
        assert!(matches!(refused, Err(NoProvider::Name(_))), "{name}: {refused:?}");
    }
    assert_eq!(server.asked(), [LIST, &format!("{LIST}.sig")]);
}

#[tokio::test]
async fn a_valid_signature_for_another_provider_or_target_does_not_authorize_an_archive() {
    let dir = tempfile::tempdir().unwrap();
    for (name, target) in [("other", TARGET), ("vm", "linux-amd64")] {
        let mut publishing = Publishing::new().provider(name, "0.1.5", PROVIDER_PROTOCOL_VERSION, "");
        let mut channels = publishing.lists.remove(name).unwrap();
        channels.target = target.into();
        publishing.lists.insert("vm".into(), channels);
        let (server, released) = publishing.serve();

        let result = kept_in(released, dir.path()).program("vm", PROVIDER_PROTOCOL_VERSION).await;

        assert!(matches!(result, Err(NoProvider::Refused { .. })), "{result:?}");
        assert_eq!(server.asked(), [LIST, &format!("{LIST}.sig")]);
    }
}
