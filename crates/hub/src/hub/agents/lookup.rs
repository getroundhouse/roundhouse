use std::time::Duration;

use protocol::model::ModelListKey;
use protocol::worker::CLI_PREPARATION;

use crate::jobs::{JobKind, Limits};

pub(super) const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(45).saturating_add(CLI_PREPARATION);

/// Allow time for a service to refuse a token and answer again after renewal. For a CLI lookup this also covers
/// starting an ephemeral Worker 7 instance, preflight's own limit, and destroying the instance on cleanup.
const LOOKUP: Limits = Limits { work: Duration::from_secs(60), after: Duration::from_secs(5) };
const PREFLIGHT_AFTER: Duration = Duration::from_secs(15);

pub(super) fn job(key: &ModelListKey) -> (JobKind, Limits) {
    match key {
        ModelListKey::Direct { .. } | ModelListKey::Static { .. } => (JobKind::LookUpModels, LOOKUP),
        ModelListKey::Preflight { .. } => {
            (JobKind::PreflightModels, Limits { work: LOOKUP.work + CLI_PREPARATION, after: PREFLIGHT_AFTER })
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::AgentKind;

    use super::super::tests::preflight_key;
    use super::*;

    #[test]
    fn only_cli_lookups_allow_time_for_installation() {
        let direct = ModelListKey::Direct {
            agent: AgentKind::Codex,
            service: protocol::model::ModelService::OpenAi,
            account: "plan".into(),
        };
        let (service, usual) = job(&direct);
        let (cli, first) = job(&preflight_key(None));
        let (_, pinned) = job(&preflight_key(Some("1.0.0")));
        assert_ne!(cli, service, "CLI downloads must leave slots for direct service requests");
        assert_eq!(usual.work, Duration::from_secs(60));
        assert!(first.work > usual.work);
        assert_eq!(first.work, pinned.work);
        assert!(first.after >= PREFLIGHT_AFTER);
    }
}
