//! What has to hold for any pairing link: a phone reads back exactly what the hub wrote, and nothing it's given can
//! make it panic.

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::{PairingCode, PairingLink};

/// Any name and code, including spaces, `+`, `&`, `%` and text that isn't ASCII, a relay of any text, and the addresses a hub
/// with none names.
fn link() -> impl Strategy<Value = PairingLink> {
    let addr = (any::<[u8; 4]>(), 1u16..).prop_map(|(ip, port)| std::net::SocketAddr::from((ip, port)));
    (".{1,30}", any::<[u8; 32]>(), ".{1,30}", proptest::option::of(".{1,30}"), vec(addr, 0..3)).prop_map(
        |(hub_name, key, code, relay, direct)| PairingLink {
            hub_name,
            hub_key: key.iter().fold(String::new(), |hex, byte| hex + &format!("{byte:02x}")),
            relay: relay.filter(|relay| !relay.is_empty()),
            direct,
            code: PairingCode::from(code),
        },
    )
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
