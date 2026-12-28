use connection_iroh::RelayMode;
use hub_endpoint::Relays;

/// `None` on a hub with other relays than Roundhouse's, since the gateway reaches hubs only through those.
pub(super) fn relays_for_gateway(relays: &Relays) -> Option<RelayMode> {
    if *relays != Relays::Roundhouse {
        return None;
    }
    relays.mode().ok()
}

#[cfg(test)]
mod tests {
    use hub_endpoint::RelayUrls;

    use super::*;

    #[test]
    fn only_a_hub_on_roundhouses_relays_can_have_a_public_address() {
        let named = Relays::Named(RelayUrls::parse("https://relay.example").unwrap());

        let has_one = |relays| relays_for_gateway(&relays).is_some();

        assert_eq!([Relays::Roundhouse, named, Relays::None].map(has_one), [true, false, false]);
    }
}
