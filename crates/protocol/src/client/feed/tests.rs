use super::{HubNotice, ObservationNotice, RecordNotice};
use crate::model::{
    ConfiguredProvider, DiffComment, DiffSide, Ending, GithubAccount, GithubSignIn, HubSettings, Level, LineCounts,
    NewWorkspaceDraft, Observation, ObservationKey, Observed, Project, ProviderStatus, Record, RecordKey, ReplyHeard,
    Rev, SettledBy, Subagent, Terminal,
};

fn hub_settings(rev: u64) -> HubSettings {
    HubSettings {
        clones: None,
        account_defaults: None,
        keep_awake: true,
        allow_asked_in_full_access: Some(true),
        browser_on: Some(false),
        computer_on: None,
        codex_apps_on: None,
        project_tool_servers: false,
        auto_update: None,
        local_project_github: None,
        github: None,
        rev: Rev::new(rev),
    }
}

fn subagent(rev: u64) -> Subagent {
    Subagent { rev: Rev::new(rev), ..crate::fixtures::subagent("c") }
}

/// Each with the key and revision it's of.
fn of_a_record() -> Vec<(HubNotice, RecordKey, Rev)> {
    let provider = ConfiguredProvider {
        settings: None,
        kind: None,
        name: "cloud".into(),
        is_default: true,
        status: ProviderStatus::Connecting,
        rev: Rev::new(1),
    };
    let project = Project { rev: Rev::new(2), ..crate::fixtures::project("r") };
    let comment = DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: DiffSide::New,
        line: 1,
        range: None,
        text: "why".into(),
        created_at_ms: 0,
        rev: Rev::new(3),
    };
    let draft = NewWorkspaceDraft { rev: Rev::new(5), ..NewWorkspaceDraft::default() };
    let terminal = Terminal { id: "t".into(), workspace_id: "w".into(), opened_at_ms: 0, rev: Rev::new(8) };
    let gone = RecordKey::Workspace { id: "w".into() };
    vec![
        (HubNotice::Provider(provider), RecordKey::Provider { name: "cloud".into() }, Rev::new(1)),
        (HubNotice::Project(project), RecordKey::Project { id: "r".into() }, Rev::new(2)),
        (HubNotice::Comment(comment), RecordKey::Comment { id: "c".into() }, Rev::new(3)),
        (HubNotice::HubSettings(hub_settings(4)), RecordKey::HubSettings, Rev::new(4)),
        (HubNotice::NewWorkspaceDraft(draft), RecordKey::NewWorkspaceDraft, Rev::new(5)),
        (
            HubNotice::Subagent(subagent(6)),
            RecordKey::Subagent { chat_id: "s".into(), subagent: "c".into() },
            Rev::new(6),
        ),
        (HubNotice::Terminal(terminal), RecordKey::Terminal { id: "t".into() }, Rev::new(8)),
        (HubNotice::Removed { record: gone.clone(), rev: Rev::new(7) }, gone, Rev::new(7)),
        (
            HubNotice::GithubAccount(GithubAccount { rev: Rev::new(8), ..crate::fixtures::github_account("g") }),
            RecordKey::GithubAccount { id: "g".into() },
            Rev::new(8),
        ),
        (
            HubNotice::GithubSignIn(GithubSignIn { rev: Rev::new(9), ..crate::fixtures::github_sign_in("s") }),
            RecordKey::GithubSignIn { id: "s".into() },
            Rev::new(9),
        ),
    ]
}

#[test]
fn a_notice_of_a_record_says_which_record_and_revision_and_goes_back_as_it_came() {
    for (notice, key, rev) in of_a_record() {
        let of = RecordNotice::try_from(notice.clone()).unwrap();

        assert_eq!((of.key(), of.rev()), (key, rev), "{notice:?}");
        assert_eq!(HubNotice::from(of), notice);
    }
}

#[test]
fn a_copy_is_the_record_it_carries() {
    let of = RecordNotice::try_from(HubNotice::Subagent(subagent(6))).unwrap();

    assert_eq!(of, RecordNotice::Copy(Record::Subagent(subagent(6))));
}

/// Each with the key and revision it's of.
fn of_an_observation() -> Vec<(HubNotice, ObservationKey, Rev)> {
    let key = ObservationKey::WorkspaceLines { workspace_id: "w".into() };
    let lines = Observed::Current { value: LineCounts { added: 3, removed: 1 } };
    let copy = Observation::WorkspaceLines { workspace_id: "w".into(), lines, rev: Rev::new(4) };
    vec![
        (HubNotice::Observation(copy), key.clone(), Rev::new(4)),
        (HubNotice::ObservationRemoved { observation: key.clone(), rev: Rev::new(5) }, key, Rev::new(5)),
    ]
}

#[test]
fn a_notice_of_an_observation_says_which_and_its_revision_and_goes_back_as_it_came() {
    for (notice, key, rev) in of_an_observation() {
        let of = ObservationNotice::try_from(notice.clone()).unwrap();

        assert_eq!((of.key(), of.rev()), (key, rev), "{notice:?}");
        assert_eq!(HubNotice::from(of), notice);
    }
}

#[test]
fn a_notice_that_is_not_of_one_record_is_handed_back() {
    let observations = of_an_observation().into_iter().map(|(notice, _, _)| notice);
    for notice in [HubNotice::Resync, HubNotice::Unknown].into_iter().chain(observations) {
        assert_eq!(RecordNotice::try_from(notice.clone()), Err(notice));
    }
}

#[test]
fn a_notice_that_is_not_of_one_observation_is_handed_back() {
    let removed = HubNotice::Removed { record: RecordKey::Workspace { id: "w".into() }, rev: Rev::new(7) };
    for notice in [HubNotice::Subagent(subagent(6)), removed, HubNotice::Resync, HubNotice::Unknown] {
        assert_eq!(ObservationNotice::try_from(notice.clone()), Err(notice));
    }
}

#[test]
fn each_notice_names_its_level() {
    let s = || Some(Level::Chat { id: "s".into() });
    let heard = ReplyHeard {
        chat_id: "s".into(),
        message: "m".into(),
        ending: Ending::ToTheEnd,
        settled_by: SettledBy::default(),
        rev: Rev::new(12),
    };
    let removed = |record| HubNotice::Removed { record, rev: Rev::new(13) };
    let workspace = || Some(Level::Workspace { id: "w".into() });
    let others = [
        (HubNotice::Workspace(crate::fixtures::workspace("w")), workspace()),
        (removed(RecordKey::Comment { id: "c".into() }), None),
        (removed(RecordKey::Terminal { id: "t".into() }), None),
        (HubNotice::Proposal(crate::fixtures::proposal("p")), s()),
        (HubNotice::ReplyHeard(heard), s()),
        (removed(RecordKey::Subagent { chat_id: "s".into(), subagent: "c".into() }), s()),
        (removed(RecordKey::ReplyHeard { chat_id: "s".into(), message: "m".into() }), s()),
        (removed(RecordKey::Proposal { id: "p".into() }), None),
        (HubNotice::Resync, None),
        (HubNotice::Unknown, None),
    ];
    let records = of_a_record().into_iter().map(|(notice, key, _)| {
        let level = if matches!(key, RecordKey::Subagent { .. }) {
            s()
        } else if matches!(key, RecordKey::Workspace { .. } | RecordKey::Comment { .. } | RecordKey::Terminal { .. }) {
            workspace()
        } else {
            Some(Level::Hub)
        };
        (notice, level)
    });
    let observations = of_an_observation().into_iter().map(|(notice, _, _)| (notice, workspace()));

    for (notice, level) in records.chain(observations).chain(others) {
        assert_eq!(notice.level(), level, "{notice:?}");
    }
}
