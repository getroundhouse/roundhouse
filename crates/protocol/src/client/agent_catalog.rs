use std::collections::HashSet;

use crate::capability::settings::ModelCatalog;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AgentDescription, ModelListKey, Rev};

#[rrpc::service]
pub trait AgentCatalog {
    /// In the order offered for a new chat. These descriptions stay fixed until the hub restarts.
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn agent_list() -> Query<Vec<AgentDescription>>;

    /// Dynamic lists in use, including pending lookups. Reading never starts discovery.
    #[subscription]
    fn current() -> State<Catalog, Change>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub entries: Vec<Entry>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    #[n(1)]
    pub key: ModelListKey,
    /// First revision held continuously. Reconnecting a login can reuse its key.
    #[n(2)]
    pub since: Rev,
    #[n(3)]
    pub choices: Choices,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choices {
    #[n(1)]
    Ready(#[n(1)] ModelCatalog),
    #[n(2)]
    Refreshing {
        #[n(1)]
        previous: Option<ModelCatalog>,
    },
    #[n(3)]
    Failed {
        #[n(1)]
        message: String,
        #[n(2)]
        previous: Option<ModelCatalog>,
    },
}

impl Choices {
    pub fn catalog(&self) -> Option<&ModelCatalog> {
        match self {
            Self::Ready(catalog) => Some(catalog),
            Self::Refreshing { previous } | Self::Failed { previous, .. } => previous.as_ref(),
        }
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    #[n(1)]
    pub put: Vec<Entry>,
    #[n(2)]
    pub remove: Vec<ModelListKey>,
}

impl Catalog {
    pub fn entry(&self, key: &ModelListKey) -> Option<&Entry> {
        self.entries.iter().find(|entry| &entry.key == key)
    }

    /// Reusing a key after withdrawal starts a new list. An earlier selection cannot name it.
    pub fn selected(&self, key: &ModelListKey, revision: Rev) -> Option<&Entry> {
        self.entry(key).filter(|entry| entry.since <= revision)
    }
}

fn keys(entries: &[Entry], through: u64) -> rrpc::Result<HashSet<&ModelListKey>> {
    let mut seen = HashSet::new();
    for entry in entries {
        if entry.since == Rev::default() || entry.since.get() > through || !seen.insert(&entry.key) {
            return Err(rrpc::Error::Malformed);
        }
    }
    Ok(seen)
}

impl rrpc::Apply<Change> for Catalog {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        keys(&self.entries, through)?;
        Ok(())
    }

    fn apply(&mut self, change: Change, through: u64) -> rrpc::Result<()> {
        let mut changed = keys(&change.put, through)?;
        if change.remove.iter().any(|key| !changed.insert(key)) {
            return Err(rrpc::Error::Malformed);
        }
        self.entries.retain(|entry| !changed.contains(&entry.key));
        self.entries.extend(change.put);
        self.through = Rev::new(through);
        Ok(())
    }

    fn progress(&mut self, through: u64) -> rrpc::Result<()> {
        self.through = Rev::new(through);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::capability::approvals::{ApprovalMode, Sandbox};
    use crate::capability::context::CacheKind;
    use crate::capability::settings::Effort;
    use crate::capability::{Capabilities, asking};
    use crate::model::{AgentDescription, AgentKind, ModelName};

    #[test]
    fn a_bad_catalog_change_cannot_partially_replace_an_offer() {
        use rrpc::Apply as _;

        use super::{Catalog, Change, Choices, Entry, ModelListKey, Rev};
        use crate::model::ModelService;

        let key =
            ModelListKey::Direct { agent: AgentKind::Codex, service: ModelService::OpenAi, account: "personal".into() };
        let entry = Entry {
            key: key.clone(),
            since: Rev::new(3),
            choices: Choices::Ready(crate::capability::settings::ModelCatalog::default()),
        };
        let initial = Catalog { through: Rev::new(4), entries: vec![entry.clone()] };
        initial.validate(4).unwrap();
        assert!(initial.selected(&key, Rev::new(2)).is_none());
        assert_eq!(initial.selected(&key, Rev::new(3)), Some(&entry));
        for change in [
            Change { put: vec![entry.clone(), entry.clone()], remove: vec![] },
            Change { put: vec![Entry { since: Rev::new(6), ..entry.clone() }], remove: vec![] },
            Change { put: vec![entry], remove: vec![key] },
        ] {
            let mut current = initial.clone();
            assert_eq!(current.apply(change, 5), Err(rrpc::Error::Malformed));
            assert_eq!(current, initial);
        }
    }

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
