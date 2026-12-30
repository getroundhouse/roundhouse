use protocol::client::{HubNotice, related_records};
use protocol::fixtures::{github_account, github_app, github_sign_in, github_user, tool_server};
use protocol::model::{
    AddressForm, AgentKind, DiffComment, DiffSide, GithubAccount, GithubAppId, GithubAppSaid, GithubRepositoryName,
    GithubUser, GithubUserId, Linking, ModelList, ModelListKey, ModelLookup, Observation, Observed, Project, Proposal,
    Reach, Record, RecordKey, Records, RepoLink, Rev, Subagent, Terminal, ToolServer, Unlinked, Workspace,
};

use crate::records::HubRecords;

fn repo(id: &str, name: &str) -> Project {
    Project { name: name.into(), rev: Rev::new(1), ..protocol::fixtures::project(id) }
}

fn workspace(id: &str, created_at_ms: i64, rev: u64) -> Workspace {
    Workspace {
        repository_id: Some("repo-r".into()),
        created_at_ms,
        rev: Rev::new(rev),
        ..protocol::fixtures::workspace(id)
    }
}

fn comment(id: &str, workspace: &str, rev: u64) -> DiffComment {
    DiffComment {
        id: id.into(),
        workspace_id: workspace.into(),
        path: "a.rs".into(),
        side: DiffSide::New,
        line: 1,
        range: None,
        text: "why".into(),
        created_at_ms: 0,
        rev: Rev::new(rev),
    }
}

fn terminal(id: &str, workspace: &str, opened_at_ms: i64, rev: u64) -> Terminal {
    Terminal { id: id.into(), workspace_id: workspace.into(), opened_at_ms, rev: Rev::new(rev) }
}

fn subagent(chat: &str, call: &str, started_at_ms: i64, rev: u64) -> Subagent {
    Subagent { chat_id: chat.into(), started_at_ms, rev: Rev::new(rev), ..protocol::fixtures::subagent(call) }
}

fn listed() -> Records {
    Records { projects: vec![repo("r2", "zeta"), repo("r", "alpha")], rev: Rev::new(7), ..Records::default() }
}

fn directory(held: &mut HubRecords, workspaces: &[Workspace]) {
    let workspaces =
        workspaces.iter().map(|w| std::sync::Arc::new(protocol::client::chat_lists::WorkspaceRow::from(w))).collect();
    held.apply_workspaces(protocol::client::chat_lists::WorkspaceIndex { workspaces }.into());
}

fn held_with_workspaces() -> HubRecords {
    let mut held = HubRecords::default();
    held.apply_list(listed());
    directory(&mut held, &[workspace("w", 10, 2), workspace("w2", 20, 3)]);
    held.apply_detail(
        protocol::client::workspaces::WorkspaceDetail {
            comments: vec![comment("c", "w", 7)],
            ..workspace("w", 10, 2).into()
        }
        .into(),
    );
    held.apply_terminals(
        protocol::client::workspaces::WorkspaceTerminals {
            id: "w".into(),
            terminals: vec![terminal("t2", "w", 10, 1), terminal("t1", "w", 30, 3)],
        }
        .into(),
    );
    held
}

fn ids<T>(items: &[T], id: impl Fn(&T) -> &str) -> Vec<&str> {
    items.iter().map(id).collect()
}

#[test]
fn each_kind_is_listed_in_the_order_views_show_it_and_found_by_its_id() {
    let held = held_with_workspaces();
    let shown = held.snapshot();
    assert_eq!(ids(shown.projects(), |r| r.name.as_str()), ["alpha", "zeta"], "by name");
    assert_eq!(ids(shown.workspaces(), |w| w.id.as_str()), ["w", "w2"], "oldest first");
    assert_eq!(shown.workspace(&"w2".into()).map(|w| w.created_at_ms), Some(20));
    assert_eq!(shown.project(&"r".into()).map(|r| r.name.as_str()), Some("alpha"));
    assert_eq!(ids(shown.comments(&"w".into()), |c| c.id.as_str()), ["c"]);
    assert!(shown.comments(&"w2".into()).is_empty());
    assert_eq!(ids(shown.terminals(&"w".into()), |t| t.id.as_str()), ["t2", "t1"], "in the order they opened");
    assert!(shown.terminals(&"w2".into()).is_empty());
}

#[test]
fn a_view_is_told_which_parts_changed_since_it_last_looked() {
    let mut held = held_with_workspaces();
    let before = held.snapshot();
    assert!(!held.snapshot().changes_since(&before).any());
    held.apply_terminals(
        protocol::client::workspaces::WorkspaceTerminals {
            id: "w2".into(),
            terminals: vec![terminal("t3", "w2", 40, 10)],
        }
        .into(),
    );
    let branches =
        protocol::model::Branches { head: protocol::model::Head::Branch { name: "another".into() }, had: vec![] };
    held.apply_detail(
        protocol::client::workspaces::WorkspaceDetail {
            branches: Observed::Current { value: branches },
            ..workspace("w", 10, 2).into()
        }
        .into(),
    );
    let now = held.snapshot();
    let changes = now.changes_since(&before);
    assert!(changes.any());
    assert!(changes.comments(&"w".into()), "one went");
    assert!(changes.terminals(&"w2".into()) && !changes.terminals(&"w".into()), "one opened, in the second");
    assert!(!changes.workspace(&"w".into()) && !changes.workspace(&"w2".into()), "no workspace's own record");
    assert!(changes.workspace_branches(&"w".into()) && !changes.workspace_branches(&"w2".into()));
    assert!(!changes.workspace_changes(&"w".into()), "the branch moved without a new diff");
    assert!(!changes.model_lists(), "no list of models");
    assert!(!now.changes_since(&now).any());
    let key =
        ModelListKey::Preflight { agent: AgentKind::Codex, provider: "local".into(), account: None, cli_version: None };
    held.apply_record(Record::ModelList(ModelList { key, lookup: ModelLookup::Asking, rev: Rev::new(11) }));
    assert!(held.snapshot().changes_since(&now).model_lists(), "one came");
}

#[test]
fn retiring_a_terminal_view_drops_only_its_list() {
    let mut held = held_with_workspaces();
    let before = held.snapshot();
    let id = "w".into();
    held.forget_terminals(&id);
    let now = held.snapshot();
    assert!(!now.terminals_loaded(&id));
    assert!(now.changes_since(&before).terminals(&id));
    assert!(!now.changes_since(&before).workspaces());
    assert_eq!(before.terminals(&id).len(), 2);
    assert_eq!(now.comments(&id).len(), 1);
}

#[test]
fn a_chats_subagents_are_listed_as_they_started_and_found_by_their_call() {
    let mut held = HubRecords::default();
    held.want_chat(&"s".into());
    let subagents = vec![subagent("s", "b", 2, 5), subagent("s", "a", 1, 4)];
    let listed = related_records::Snapshot {
        starts: Vec::new(),
        chat_id: "s".into(),
        subagents,
        proposals: Vec::new(),
        open_questions: Vec::new(),
        replies_heard: Vec::new(),
        observations: Vec::new(),
        rev: Rev::new(5),
    };
    held.related(&std::sync::Arc::new(listed));
    let before = held.snapshot();

    held.apply_notice(HubNotice::Subagent(subagent("s", "a", 1, 6)));
    let now = held.snapshot();

    assert_eq!(ids(now.subagents(&"s".into()), |s| s.call.as_str()), ["a", "b"]);
    assert_eq!(now.subagent(&"s".into(), &"a".into()).map(|s| s.rev), Some(Rev::new(6)));
    assert!(now.changes_since(&before).subagents(&"s".into()));
    assert!(!now.changes_since(&before).subagents(&"t".into()));
    let unchanged = |snapshot: &super::Snapshot| snapshot.subagent(&"s".into(), &"b".into()).cloned().unwrap();
    assert!(std::sync::Arc::ptr_eq(&unchanged(&before), &unchanged(&now)), "one that didn't change is shared");
    let gone = RecordKey::Subagent { chat_id: "s".into(), subagent: subagent("s", "b", 2, 5).id.clone() };
    assert!(held.apply_notice(HubNotice::Removed { record: gone, rev: Rev::new(7) }), "removed, as a record can be");
    assert_eq!(ids(held.snapshot().subagents(&"s".into()), |s| s.call.as_str()), ["a"]);
}

#[test]
fn what_a_hub_says_of_github_is_listed_in_the_order_views_show_it_and_found_by_its_id() {
    let account = |id: &str, number: u64| GithubAccount { user: github_user(number), ..github_account(id) };
    let named = |id: &str, name: &str| Observation::GithubUsername {
        account: id.into(),
        username: Observed::Current { value: name.into() },
        rev: Rev::new(1),
    };
    let app_said = |id: u64, name: &str| Observation::GithubAppSaid {
        app: GithubAppId::new(id),
        said: Observed::Current {
            value: GithubAppSaid {
                slug: name.into(),
                name: name.to_string(),
                owner: GithubUser { id: GithubUserId::new(1), name: "ada".into() },
            },
        },
        rev: Rev::new(1),
    };
    let mut held = HubRecords::default();

    held.apply_list(Records {
        github_accounts: vec![account("g4", 7), account("g3", 2), account("g2", 1), account("g1", 1)],
        github_sign_ins: vec![github_sign_in("s")],
        github_apps: [6, 9, 8, 7].map(github_app).to_vec(),
        observations: vec![
            named("g3", "bea"),
            named("g2", "Ada"),
            named("g1", "ada"),
            app_said(9, "bea-roundhouse"),
            app_said(8, "Ada-roundhouse"),
            app_said(7, "ada-roundhouse"),
        ],
        rev: Rev::new(1),
        ..Records::default()
    });
    let shown = held.snapshot();

    let accounts: Vec<&str> = shown.github_accounts().iter().map(|a| a.id.as_str()).collect();
    assert_eq!(accounts, ["g1", "g2", "g3", "g4"], "by name in any case, then ID, then the one not named");
    let usernames: Vec<String> = shown.github_accounts().iter().map(|a| shown.github_username(a).to_string()).collect();
    assert_eq!(usernames, ["ada", "Ada", "bea", "#7"], "by its number, where its name isn't known");
    assert_eq!(shown.github_sign_in(&"s".into()).map(|s| s.status.is_waiting()), Some(true));
    assert_eq!(shown.github_sign_ins().count(), 1);
    let apps: Vec<u64> = shown.github_apps().iter().map(|a| a.id.get()).collect();
    assert_eq!(apps, [7, 8, 9, 6], "by name in any case, then number, then the one not named");
    let nine = shown.github_app(GithubAppId::new(9)).unwrap();
    assert_eq!(shown.github_app_said(nine).map(|said| said.name.as_str()), Some("bea-roundhouse"));
    assert!(shown.github_account(&"gone".into()).is_none() && shown.github_sign_in(&"gone".into()).is_none());
    assert!(shown.github_app(GithubAppId::new(1)).is_none());
}

fn reach_of(repo: &str, reach: Reach, rev: u64) -> Observation {
    Observation::RepositoryReach { repo: repo.into(), reach: Observed::Current { value: reach }, rev: Rev::new(rev) }
}

#[test]
fn a_workspace_says_what_a_push_from_it_meets_by_its_repositorys_reach() {
    let repository = GithubRepositoryName::named("example/project");
    let reason = "Permission denied to ada.".into();
    let refused = Reach::Refused { repository, username: "ada".into(), reason, installation: None };
    let mut held = HubRecords::default();
    held.apply_list(Records {
        providers: vec![super::of_providers::configured("vms".into())],

        observations: vec![
            reach_of("repo-r", refused.clone(), 6),
            protocol::fixtures::observed::managed_provider("vms"),
        ],
        ..listed()
    });

    directory(&mut held, &[Workspace { provider: "vms".into(), ..workspace("w", 10, 2) }]);
    let shown = held.snapshot();
    let providers = shown.provider_configurations();
    assert_eq!(shown.github_reach(&"repo-r".into()), Some(&refused));
    assert_eq!(
        shown.in_workspace(&"w".into()).unwrap().github_reach(Some(&providers)),
        Some(&refused),
        "its repository's"
    );
    assert_eq!(shown.github_reach(&"r2".into()), None, "not checked yet");

    held.apply_notice(HubNotice::Observation(reach_of("repo-r", Reach::NotOnGithub, 8)));
    assert_eq!(
        held.snapshot().in_workspace(&"w".into()).unwrap().github_reach(Some(&providers)),
        Some(&Reach::NotOnGithub)
    );
}

#[test]
fn a_project_is_called_what_github_calls_its_linked_repository_or_says_why_it_isnt_linked() {
    let link = RepoLink::Github { id: "R_project".into(), by: AddressForm::Https };
    let linked = Project { link: Linking::Linked { link }, ..protocol::fixtures::project("r") };
    let not_linked = Linking::NotLinked { repository: GithubRepositoryName::named("example/private") };
    let unlinked = Project { link: not_linked, ..protocol::fixtures::project("r2") };
    let said = |name: &str, rev| Observation::GithubRepository {
        id: "R_project".into(),
        said: Observed::Current { value: protocol::fixtures::github_repository_said(name) },
        rev: Rev::new(rev),
    };
    let why = Observation::RepositoryUnlinked {
        repo: "r2".into(),
        why: Observed::Current { value: Unlinked::NotFound { said: "Could not resolve.".into() } },
        rev: Rev::new(3),
    };
    let mut held = HubRecords::default();
    held.apply_list(Records { observations: vec![said("example/project", 2), why], ..listed() });

    let before = held.snapshot();
    held.apply_notice(HubNotice::Observation(said("example/renamed", 9)));

    let named = |name| Some(GithubRepositoryName::named(name));
    assert_eq!(before.github_name(&linked.link).cloned(), named("example/project"));
    assert_eq!(held.snapshot().github_name(&linked.link).cloned(), named("example/renamed"), "renamed on GitHub");
    assert_eq!(before.github_name(&unlinked.link), None);
    assert_eq!(before.unlinked(&"r2".into()), Some(&Unlinked::NotFound { said: "Could not resolve.".into() }));
    assert_eq!(before.unlinked(&"r".into()), None);
}

#[test]
fn a_workspace_on_a_provider_left_to_its_machine_says_nothing_of_its_repositorys_reach() {
    let repository = GithubRepositoryName::named("example/project");
    let refused = Reach::Refused { repository, username: "ada".into(), reason: "No.".into(), installation: None };
    let observations =
        vec![reach_of("repo-r", refused.clone(), 2), protocol::fixtures::observed::managed_provider("vms")];
    let on_vms = Workspace { provider: "vms".into(), ..workspace("w2", 20, 3) };
    let mut held = HubRecords::default();
    held.apply_list(Records {
        providers: vec![super::of_providers::configured("vms".into())],

        observations,
        ..listed()
    });

    directory(&mut held, &[workspace("w", 10, 2), on_vms]);
    let shown = held.snapshot();
    let mut providers = shown.provider_configurations();
    assert_eq!(shown.in_workspace(&"w".into()).unwrap().github_reach(None), None, "on the local provider");
    let managed = shown.in_workspace(&"w2".into()).unwrap();
    assert_eq!(managed.github_reach(Some(&providers)), Some(&refused));
    for hint in [Some(false), None] {
        providers.display.get_mut(&managed.workspace().provider).unwrap().project_github = hint;
        assert_eq!(managed.github_reach(Some(&providers)), None);
    }
    let mut settings = crate::records::laws::settings(false, 8);
    settings.local_project_github = Some(true);
    held.apply_notice(HubNotice::HubSettings(settings));
    assert_eq!(held.snapshot().in_workspace(&"w".into()).unwrap().github_reach(None), Some(&refused));
}

#[test]
fn a_chats_proposals_are_followed_with_its_subagents_and_their_changes_told_apart() {
    let mut held = HubRecords::default();
    let proposal = |rev: u64| Proposal { rev: Rev::new(rev), ..protocol::fixtures::proposal("p") };
    assert!(!held.apply_notice(HubNotice::Proposal(proposal(1))), "nobody follows the chat");
    held.want_chat(&"s".into());
    let before = held.snapshot();

    held.apply_notice(HubNotice::Proposal(proposal(2)));
    let now = held.snapshot();

    let changes = now.changes_since(&before);
    assert!(changes.any() && changes.proposals(&"s".into()) && !changes.subagents(&"s".into()));
    assert_eq!(now.proposal(&"s".into(), &"p".into()).map(|p| p.rev), Some(Rev::new(2)));
    assert!(held.forget_chat(&"s".into()));
    assert!(held.snapshot().proposals(&"s".into()).is_empty());
    assert!(!held.apply_notice(HubNotice::Proposal(proposal(3))), "let go of, so nothing of it is kept");
}

#[test]
fn settings_uses_artwork_only_from_a_chat_reporting_that_project_server_by_id() {
    use protocol::capability::setup::{ServerIcon, ServerState, ToolServerState};
    let mut held = HubRecords::default();
    let mut records = listed();
    let server = tool_server("linear");
    let mut reported = ToolServerState::new("OldName".into(), ServerState::Connected);
    reported.hubs = Some(server.id.clone());
    reported.icons = [ServerIcon { src: "data:image/png;base64,AAAA".into(), sizes: Vec::new(), theme: None }].into();
    records.tool_servers.push(server.clone());
    let other = &mut records.projects[0];
    other.tool_servers = Some([].into());
    let here = &mut records.projects[1];
    here.tool_servers = Some([server.id.clone()].into());
    directory(&mut held, &[Workspace { project_id: here.id.clone(), ..workspace("w", 10, 2) }]);
    held.apply_list(records);
    let chat = "s".into();
    held.want_chat(&chat);
    let observation = protocol::fixtures::observed::tool_servers("s", vec![reported.clone()]);
    held.related(&std::sync::Arc::new(related_records::Snapshot {
        chat_id: chat.clone(),
        rev: Rev::new(7),
        observations: vec![observation.try_into().unwrap()],
        starts: Vec::new(),
        subagents: Vec::new(),
        proposals: Vec::new(),
        open_questions: Vec::new(),
        replies_heard: Vec::new(),
    }));

    let snapshot = held.snapshot();
    let project = snapshot.project(&"r".into()).unwrap();
    assert_eq!(snapshot.tool_server_icons(project).get(&server.id), Some(&reported.icons));
    let other = snapshot.project(&"r2".into()).unwrap();
    assert!(snapshot.tool_server_icons(other).is_empty());

    assert!(held.forget_chat(&chat));
    let settings = held.snapshot();
    assert!(settings.tool_servers_said(&chat).is_none());
    assert_eq!(settings.tool_server_icons(project).get(&server.id), Some(&reported.icons));
    assert!(settings.tool_server_icons(other).is_empty());

    assert!(held.remove(&RecordKey::ToolServer { id: server.id.clone() }, Rev::new(8)));
    assert!(held.apply_record(Record::ToolServer(ToolServer { rev: Rev::new(9), ..server })));
    assert!(held.snapshot().tool_server_icons(project).is_empty());
}
