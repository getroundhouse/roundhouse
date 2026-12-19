//! One pair of pipes for one child, with the profile selected before either side writes.

pub struct ProviderV2;

impl rrpc::Profile for ProviderV2 {
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/provider/2", 8 << 20);
}

// Interactive reads have two seconds after registration for their remaining pages.
const INITIAL_READ: std::time::Duration = std::time::Duration::from_secs(5);

#[rrpc::protocol(
    profile = ProviderV2,
    caller = rrpc::Side::Initiator,
    subscription_open_timeout = super::machines::OPEN_TIMEOUT,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait HubToProvider: super::machines::Machines + super::inventory::Instances {}

#[test]
fn the_provider_preface_identifies_both_protocols() {
    assert_eq!(rrpc::protocol_id::<ProviderV2>(), "roundhouse/provider/2/rrpc/2");
}
