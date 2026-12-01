use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::{Fingerprint, PairingCode, PairingLink};

/// Any name and code, including spaces, `+`, `&`, `%` and text that isn't ASCII, hosts as a hub writes them, and any direct addresses.
fn link() -> impl Strategy<Value = PairingLink> {
    let host =
        ("[a-zA-Z0-9.-]{1,20}|[0-9]{1,3}(\\.[0-9]{1,3}){3}", 1u16..).prop_map(|(host, port)| format!("{host}:{port}"));
    let direct = (any::<std::net::IpAddr>(), any::<u16>()).prop_map(|(ip, port)| std::net::SocketAddr::new(ip, port));
    (".{1,30}", vec(host, 1..5), any::<[u8; 32]>(), ".{1,30}", proptest::option::of(".{1,30}"), vec(direct, 0..4))
        .prop_map(|(hub_name, hosts, digest, code, relay, direct)| PairingLink {
            hub_name,
            hub_key: Some(digest.iter().fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"))),
            relay: relay.filter(|relay| !relay.is_empty()),
            direct,
            hosts,
            fingerprint: Fingerprint::of_sha256(digest),
            code: PairingCode::from(code),
        })
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn a_link_reads_back_as_it_was_written(link in link()) {
        prop_assert_eq!(PairingLink::parse(&link.to_string()), Ok(link));
    }

    #[test]
    fn anything_after_the_prefix_is_read_without_panicking(rest in ".{0,200}") {
        let _ = PairingLink::parse(&format!("roundhouse://pair?{rest}"));
    }
}
