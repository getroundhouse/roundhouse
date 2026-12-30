use protocol::client::HubNotice;
use protocol::model::{LineCounts, Observation, Observed, Rev};

use crate::hub::Hub;
pub(super) use crate::hub::tests::changes;

pub(super) fn declaration() -> protocol::model::ProviderDeclaration {
    protocol::model::ProviderDeclaration {
        info: None,
        capabilities: protocol::provider::Capabilities::default(),
        environment: protocol::provider::WorkerEnvironment::HUB_MACHINE,
    }
}

pub(super) fn lines(added: u64, removed: u64) -> LineCounts {
    LineCounts { added, removed }
}

pub(super) fn of_w(said: Observed<LineCounts>, rev: Rev) -> Observation {
    Observation::WorkspaceLines { workspace_id: "w".into(), lines: said, rev }
}

pub(super) fn as_of(value: LineCounts, as_of_ms: i64) -> Observed<LineCounts> {
    Observed::AsOf { value, as_of_ms }
}

pub(super) async fn listed(hub: &Hub) -> (Vec<Observation>, Rev) {
    hub.observations_at(&protocol::model::Level::Workspace { id: "w".into() }).await.unwrap()
}

pub(super) fn told(feed: &mut crate::hub::Notices) -> Vec<HubNotice> {
    std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone)).collect()
}

pub(super) fn told_copy(feed: &mut crate::hub::Notices) -> Observation {
    match told(feed).as_slice() {
        [HubNotice::Observation(observation)] => observation.clone(),
        told => panic!("not one copy of an observation: {told:?}"),
    }
}
