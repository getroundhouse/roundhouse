//! One observation on the connection bound by Machines.open. An instance name can be reused, so this
//! list cannot prove the loss of an allocation or the exit of a worker.

use std::collections::HashSet;
use std::time::Duration;

use super::Instance;
use super::machines::identifier;

// A provider can have to read several pages from a remote service.
pub const INVENTORY_READ_TIMEOUT: Duration = Duration::from_secs(15);

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inventory {
    #[n(1)]
    Snapshot(#[n(1)] Vec<Instance>),
    #[n(2)]
    Unavailable,
}

impl Inventory {
    pub fn validate(&self) -> rrpc::Result<()> {
        if let Self::Snapshot(rows) = self {
            let mut seen = HashSet::new();
            for row in rows {
                if !identifier(row.instance_id.as_str())
                    || !seen.insert(&row.instance_id)
                    || row.epoch.as_ref().is_some_and(|id| row.base_image || !identifier(id.as_str()))
                {
                    return Err(rrpc::Error::Malformed);
                }
            }
        }
        Ok(())
    }
}

#[rrpc::service]
pub trait Instances {
    /// Each update replaces the complete observation. Unavailable leaves the last successful reading stale.
    #[subscription(read_timeout = INVENTORY_READ_TIMEOUT)]
    fn inventory() -> State<Inventory, Inventory>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::InstanceState;
    use crate::provider::v2::HubToProvider;

    #[test]
    fn only_inventory_gets_the_longer_read_budget_and_registration_stays_short() {
        let spec = HubToProvider::spec();
        let method = spec.method("Instances.inventory").unwrap();
        assert_eq!(method.kind, rrpc::Kind::State);
        assert_eq!(method.timeout, Some(Duration::from_secs(15)));
        assert_eq!(spec.open_timeout, Duration::from_secs(3));
        assert_eq!(spec.read_timeout, Duration::from_secs(5));
    }

    #[test]
    fn an_invalid_identifier_or_repeated_name_invalidates_the_whole_inventory() {
        let machine =
            Instance { instance_id: "ready".into(), state: InstanceState::Running, base_image: false, epoch: None };
        for other in ["", "..", "a/b", "name\n", "ready"] {
            let image =
                Instance { instance_id: other.into(), state: InstanceState::Stopped, base_image: true, epoch: None };
            assert_eq!(Inventory::Snapshot(vec![machine.clone(), image]).validate(), Err(rrpc::Error::Malformed));
        }
        for (id, base_image) in [("", false), ("a/b", false), ("local:42", true)] {
            let row = Instance { epoch: Some(id.into()), base_image, ..machine.clone() };
            assert_eq!(Inventory::Snapshot(vec![row]).validate(), Err(rrpc::Error::Malformed));
        }
    }
}
