use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::AgentDescription;

#[rrpc::service]
pub trait AgentCatalog {
    /// In the order offered for a new chat. These descriptions stay fixed until the hub restarts.
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn agent_list() -> Query<Vec<AgentDescription>>;
}

#[cfg(test)]
mod tests {
    use crate::capability::approvals::{ApprovalMode, Sandbox};
    use crate::capability::context::CacheKind;
    use crate::capability::settings::Effort;
    use crate::capability::{Capabilities, asking};
    use crate::model::{AgentDescription, AgentKind, ModelName};

    #[test]
    fn a_new_effort_offer_and_cache_kind_leave_the_rest_of_the_catalog_readable() {
        let bytes = [
            // Two agents. Claude's settings (7) include a static model list with one offer.
            0x82, 0xa4, 1, 0x82, 1, 0xa0, 2, 0xa2, 7, 0xa1, 1, 0x82, 2, 0xa1, 1, 0xa1, 1, 0x81, 0xa7, 1, 0x61, b'm', 2,
            0x61, b'M', // Efforts (5) include a future offer, a new level and the known default (6).
            5, 0x83, 0x82, 23, 0xa1, 1, 0x81, 0xf4, 0x82, 2, 0xa1, 1, 0x64, b'd', b'e', b'e', b'p', 0x82, 2, 0xa1, 1,
            0x64, b'h', b'i', b'g', b'h', 6, 0x64, b'h', b'i', b'g', b'h', 7, 0x80, 8, 0x80, 11, 0x82, 1, 0xa0,
            // Context (9) reports a new cache kind. The second agent is unfamiliar.
            9, 0xa1, 9, 0xa1, 1, 0x82, 23, 0xa0, 3, 0x61, b'C', 4, 0x60, 0xa4, 1, 0x82, 23, 0xa0, 2, 0xa0, 3, 0x61,
            b'X', 4, 0x60,
        ];
        let agents: Vec<AgentDescription> = rrpc::decode(&bytes).unwrap();
        let [claude, other] = agents.as_slice() else { panic!("{agents:?}") };
        assert_eq!((claude.kind, other.kind), (AgentKind::Claude, AgentKind::Unknown));
        assert_eq!(
            claude.efforts_for(&ModelName::named("m")),
            [Effort::Unknown, Effort::from("deep".to_string()), Effort::High]
        );
        assert_eq!(claude.defaults().effort, Some(Effort::High));
        assert_eq!(claude.capabilities.context.cache.as_ref().unwrap().kind, CacheKind::Unknown);
    }

    #[test]
    fn an_unknown_sandbox_stays_a_restriction_and_missing_claims_stay_absent() {
        let mode = [0xa4, 1, 0x82, 3, 0xa0, 2, 0x82, 1, 0xa0, 3, 0x82, 23, 0xa0, 4, 0xf4];
        let mode: ApprovalMode = rrpc::decode(&mode).unwrap();
        assert_eq!(mode.sandbox, Some(Sandbox::Unknown));
        assert!(!mode.is_known());

        // Area 6 claims chat questions (2) and an unfamiliar capability. Area 23 is new too.
        let claims: Capabilities = rrpc::decode(&[0xa2, 6, 0xa2, 2, 0xa0, 23, 0xa0, 23, 0xa0]).unwrap();
        assert!(claims.has(asking::Capability::ChatQuestions));
        assert!(!claims.has(asking::Capability::Questions));
        assert!(claims.settings.models.is_none());
    }

    #[test]
    fn a_catalog_cannot_bypass_model_name_checks() {
        let invalid = rrpc::encode("with space").unwrap();
        assert_eq!(rrpc::decode::<ModelName>(&invalid), Err(rrpc::Error::Malformed));
    }
}
