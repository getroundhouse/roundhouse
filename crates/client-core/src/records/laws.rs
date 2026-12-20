use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::{Config, RngSeed};
use protocol::model::{
    Account, HubSettings, HubUpdate, NewWorkspaceDraft, Record, Session, SessionId, Title, ToolServer, ToolServerName,
};

use super::*;

#[derive(Clone, Debug)]
struct Hub {
    notices: Vec<HubNotice>,
    /// `lists[n]` is what a list says after `n` changes.
    lists: Vec<Records>,
}

#[derive(Clone, Copy, Debug)]
enum Delivery {
    Notice(usize),
    List(usize),
}

fn session(id: &SessionId, title: u8, rev: u64) -> Session {
    Session { title: Title::tidied(&title.to_string()), rev: Rev::new(rev), ..protocol::fixtures::session(id.as_str()) }
}

impl Hub {
    /// Few records, so changes land on the same ones often. A removed record never comes back, as an
    /// ID is never reused.
    fn run(changes: &[(u8, u8)]) -> Hub {
        let mut held: Vec<Session> = Vec::new();
        let mut removed: Vec<SessionId> = Vec::new();
        // From 1, as a hub's counter starts.
        let rev_at = |count: usize| u64::try_from(count).unwrap() + 1;
        let mut hub =
            Hub { notices: Vec::new(), lists: vec![Records { rev: Rev::new(rev_at(0)), ..Records::default() }] };
        for &(which, what) in changes {
            let id = SessionId::from(format!("s{which}"));
            if removed.contains(&id) {
                continue;
            }
            let rev = rev_at(hub.notices.len() + 1);
            if what == 0 {
                if !held.iter().any(|s| s.id == id) {
                    continue;
                }
                held.retain(|s| s.id != id);
                removed.push(id.clone());
                hub.notices.push(HubNotice::Removed { record: RecordKey::Session { id }, rev: Rev::new(rev) });
            } else {
                let put = session(&id, what, rev);
                held.retain(|s| s.id != id);
                held.push(put.clone());
                hub.notices.push(HubNotice::Session(put));
            }
            hub.lists.push(Records { sessions: held.clone(), rev: Rev::new(rev), ..Records::default() });
        }
        hub
    }

    fn deliver(&self, records: &mut HubRecords, delivery: Delivery) {
        match delivery {
            Delivery::Notice(at) => records.apply_notice(self.notices[at].clone()),
            Delivery::List(at) => records.apply_list(self.lists[at].clone()),
        };
    }

    fn now(&self) -> Vec<Session> {
        let mut now = HubRecords::default();
        now.apply_list(self.lists.last().unwrap().clone());
        sessions(&now)
    }
}

fn sessions(records: &HubRecords) -> Vec<Session> {
    let mut sessions: Vec<Session> = records.snapshot().every_session().cloned().collect();
    sessions.sort_by(|a, b| a.id.cmp(&b.id));
    sessions
}

fn changes() -> impl Strategy<Value = Vec<(u8, u8)>> {
    vec((0u8..4, 0u8..4), 0..24)
}

fn everything_in_any_order() -> impl Strategy<Value = (Hub, Vec<Delivery>)> {
    (changes(), vec(any::<Index>(), 0..6), vec(any::<Index>(), 0..4)).prop_flat_map(|(changes, again, lists)| {
        let hub = Hub::run(&changes);
        let mut deliveries = Vec::from_fn(hub.notices.len(), Delivery::Notice);
        if !hub.notices.is_empty() {
            deliveries.extend(again.iter().map(|i| Delivery::Notice(i.index(hub.notices.len()))));
        }
        deliveries.extend(lists.iter().map(|i| Delivery::List(i.index(hub.lists.len()))));
        (Just(hub), Just(deliveries).prop_shuffle())
    })
}

fn some_lost_then_a_list() -> impl Strategy<Value = (Hub, Vec<Delivery>)> {
    (changes(), vec(any::<Index>(), 0..12), vec(any::<Index>(), 0..4)).prop_flat_map(|(changes, kept, lists)| {
        let hub = Hub::run(&changes);
        let mut deliveries: Vec<Delivery> = Vec::new();
        if !hub.notices.is_empty() {
            deliveries.extend(kept.iter().map(|i| Delivery::Notice(i.index(hub.notices.len()))));
        }
        deliveries.extend(lists.iter().map(|i| Delivery::List(i.index(hub.lists.len()))));
        (Just(hub), Just(deliveries).prop_shuffle())
    })
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn any_order_ends_with_what_the_hub_has((hub, deliveries) in everything_in_any_order()) {
        let mut records = HubRecords::default();

        for delivery in deliveries {
            hub.deliver(&mut records, delivery);
        }

        prop_assert_eq!(sessions(&records), hub.now());
    }

    #[test]
    fn a_list_after_the_last_change_makes_up_for_lost_notices((hub, deliveries) in some_lost_then_a_list()) {
        let mut records = HubRecords::default();

        for delivery in deliveries {
            hub.deliver(&mut records, delivery);
        }
        hub.deliver(&mut records, Delivery::List(hub.lists.len() - 1));

        prop_assert_eq!(sessions(&records), hub.now());
    }
}

struct Kind {
    name: &'static str,
    /// Each `version` is a different copy of the same record.
    copy: fn(version: u8, rev: u64) -> Record,
    /// `None` for a kind the hub has only one of.
    other: Option<fn(rev: u64) -> Record>,
    shown: fn(&HubRecords, &RecordKey) -> Option<Record>,
}

fn kinds() -> [Kind; 5] {
    [
        Kind {
            name: "what a hub found in the update feed",
            copy: |version, rev| {
                let looked_at_ms = i64::from(version);
                let update = HubUpdate { looked_at_ms, problem: None, attempt: None, rev: Rev::new(rev) };
                Record::HubUpdate(update)
            },
            other: None,
            shown: |held, _| held.snapshot().hub_update().cloned().map(Record::HubUpdate),
        },
        Kind {
            name: "a hub's settings",
            copy: |version, rev| Record::HubSettings(settings(version == 2, rev)),
            other: None,
            shown: |held, _| held.snapshot().hub_settings().cloned().map(Record::HubSettings),
        },
        Kind {
            name: "what's in the new workspace dialog",
            copy: |version, rev| Record::NewWorkspaceDraft(dialog(&format!("fix the login {version}"), rev)),
            other: None,
            shown: |held, _| held.snapshot().new_workspace_draft().cloned().map(Record::NewWorkspaceDraft),
        },
        Kind {
            name: "an account",
            copy: |version, rev| Record::Account(account("ada", version * 4, rev)),
            other: Some(|rev| Record::Account(account("grace", 80, rev))),
            shown: |held, key| {
                let RecordKey::Account { id } = key else { return None };
                held.snapshot().account(id).cloned().map(Record::Account)
            },
        },
        Kind {
            name: "a tool server",
            copy: |version, rev| Record::ToolServer(tool_server("linear", &format!("Linear {version}"), rev)),
            other: Some(|rev| Record::ToolServer(tool_server("docs", "Docs", rev))),
            shown: |held, key| {
                let RecordKey::ToolServer { id } = key else { return None };
                held.snapshot().tool_server(id).cloned().map(Record::ToolServer)
            },
        },
    ]
}

fn listed(records: impl IntoIterator<Item = Record>, rev: u64) -> Records {
    let mut list = Records { rev: Rev::new(rev), ..Records::default() };
    for record in records {
        match record {
            Record::Project(project) => list.projects.push(project),
            Record::Repository(repository) => list.repositories.push(repository),
            Record::Workspace(workspace) => list.workspaces.push(workspace),
            Record::Session(session) => list.sessions.push(session),
            Record::Comment(comment) => list.comments.push(comment),
            Record::HubSettings(settings) => list.hub_settings = Some(settings),
            Record::HubUpdate(update) => list.hub_update = Some(update),
            Record::Account(account) => list.accounts.push(account),
            Record::NewWorkspaceDraft(draft) => list.new_workspace_draft = Some(draft),
            Record::GithubAccount(account) => list.github_accounts.push(account),
            Record::GithubSignIn(sign_in) => list.github_sign_ins.push(sign_in),
            Record::GithubApp(app) => list.github_apps.push(app),
            Record::ToolServer(server) => list.tool_servers.push(server),
            Record::Terminal(terminal) => list.terminals.push(terminal),
            Record::Provider(provider) => list.providers.push(provider),
            Record::ModelList(model_list) => list.model_lists.push(model_list),
            Record::Subagent(_) => panic!("a subagent is listed with its session, not in a list of everything"),
            Record::Proposal(_) => panic!("a proposal is listed with its session, not in a list of everything"),
            Record::OpenQuestion(_) => panic!("open questions are listed with their chat"),
            Record::ReplyHeard(_) => {
                panic!("how a reply was heard is listed with its session, not in a list of everything")
            }
        }
    }
    list
}

#[test]
fn every_kind_of_record_keeps_its_newest_copy_as_a_session_does() {
    for Kind { name, copy, other, shown } in kinds() {
        let mut held = HubRecords::default();
        let other = other.map(|other| other(3));
        let with_other = |record: Record| [Some(record), other.clone()].into_iter().flatten();
        let key = copy(1, 2).key();
        assert_eq!(shown(&held, &key), None, "{name}, until the list has arrived");
        held.apply_list(listed([], 1));
        assert_eq!(shown(&held, &key), None, "{name}, from a hub that has none");

        assert!(held.apply_list(listed(with_other(copy(1, 2)), 3)), "{name}, in a list");
        assert!(held.apply_notice(copy(2, 5).into()), "{name}, in a newer notice");
        assert!(!held.apply_notice(copy(3, 4).into()), "{name}, in an older copy that arrives late");

        assert_eq!(shown(&held, &key), Some(copy(2, 5)), "{name}");
        if let Some(other) = &other {
            assert_eq!(shown(&held, &other.key()), Some(other.clone()), "another of {name} keeps its own copy");
        }
        held.apply_list(listed(with_other(copy(1, 2)), 4));
        assert_eq!(shown(&held, &key), Some(copy(2, 5)), "{name}, after a list from before the change");
        held.apply_list(listed(with_other(copy(2, 5)), 6));
        assert_eq!(shown(&held, &key), Some(copy(2, 5)), "{name}, after a list from after it");
        held.apply_list(listed([], 9));
        let other_shown = other.as_ref().and_then(|other| shown(&held, &other.key()));
        assert_eq!((shown(&held, &key), other_shown), (None, None), "{name}, after a list without it");
    }
}

pub(super) fn settings(keep_awake: bool, rev: u64) -> HubSettings {
    HubSettings {
        clones: None,
        account_defaults: None,
        keep_awake,
        allow_asked_in_full_access: Some(false),
        browser_on: Some(false),
        computer_on: Some(false),
        codex_apps_on: Some(false),
        project_tool_servers: false,
        auto_update: None,
        local_project_github: None,
        github: None,
        rev: Rev::new(rev),
    }
}

fn dialog(text: &str, rev: u64) -> NewWorkspaceDraft {
    NewWorkspaceDraft { text: text.to_string(), rev: Rev::new(rev), ..NewWorkspaceDraft::default() }
}

fn tool_server(id: &str, name: &str, rev: u64) -> ToolServer {
    ToolServer {
        name: ToolServerName::stored(name.to_string()),
        rev: Rev::new(rev),
        ..protocol::fixtures::tool_server(id)
    }
}

fn account(id: &str, used_at_ms: u8, rev: u64) -> Account {
    Account { used_at_ms: Some(i64::from(used_at_ms)), rev: Rev::new(rev), ..protocol::fixtures::account(id) }
}
