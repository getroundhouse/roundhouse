use protocol::capability::Claimed;
use protocol::capability::setup::{ConnectsAgain, ListsTools, ServerState, ToolServerState};
use protocol::client::chat_controls::ChatControlState;
use protocol::client::related_records;
use protocol::fixtures::{self, observed};
use protocol::model::{
    Project, Records, Rev, RunCapabilities, RunId, ToolServer, ToolServerAuth, ToolServerName, ToolSignInStatus,
};

use super::{
    ChatToolServer, ChatToolServers, OwnToolServers, ReloadRequest, SignIn, SignInFor, SignInStands, Stands, Tone,
    ToolServerNames, WaitingForTools,
};
use crate::records::{HubRecords, Snapshot};

pub(super) fn named(id: &str, name: &str) -> ToolServer {
    ToolServer { name: ToolServerName::stored(name.into()), ..fixtures::tool_server(id) }
}

pub(super) fn needing_sign_in(id: &str, name: &str) -> ToolServer {
    ToolServer { name: ToolServerName::stored(name.into()), ..fixtures::tool_server_needing_sign_in(id) }
}

pub(super) fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
    ToolServerState { hubs: hubs.map(Into::into), ..ToolServerState::new(name.into(), state) }
}

/// The chat's project has each of `servers`.
pub(super) fn held(servers: Vec<ToolServer>, said: Option<Vec<ToolServerState>>) -> Snapshot {
    holding(fixtures::chat_with_tool_servers(servers), said)
}

/// The hub has `servers`, of which the chat's project lists `theirs`.
fn held_with(servers: Vec<ToolServer>, theirs: &[&str], said: Option<Vec<ToolServerState>>) -> Snapshot {
    let mut listed = fixtures::chat_with_tool_servers(servers);
    listed.projects = vec![listing("r", theirs)];
    holding(listed, said)
}

fn holding(listed: Records, said: Option<Vec<ToolServerState>>) -> Snapshot {
    let observations = said.map(|said| observed::tool_servers("s", said).try_into().unwrap()).into_iter().collect();
    let mut held = HubRecords::default();
    held.apply_list(listed);
    held.apply_workspaces(
        protocol::client::chat_lists::WorkspaceIndex {
            workspaces: vec![protocol::fixtures::workspace_row("w").into()],
        }
        .into(),
    );
    held.want_chat(&"s".into());
    held.related(&std::sync::Arc::new(related_records::Snapshot {
        starts: Vec::new(),
        chat_id: "s".into(),
        subagents: Vec::new(),
        proposals: Vec::new(),
        open_questions: Vec::new(),
        replies_heard: Vec::new(),
        observations,
        rev: Rev::new(1),
    }));
    held.snapshot()
}

fn chat(says: bool) -> ChatControlState {
    let mut claims = fixtures::claude_claims();
    claims.setup.tool_servers = says.then_some(Claimed {});
    let agent_capabilities = Some(RunCapabilities::new(RunId::new(1), claims));
    let mut detail = fixtures::open_chat("s");
    detail.agent.capabilities = agent_capabilities;
    detail
}

/// The project `id`, whose record lists `servers`.
fn listing(id: &str, servers: &[&str]) -> Project {
    Project { tool_servers: Some(servers.iter().map(|id| (*id).into()).collect()), ..fixtures::project(id) }
}

fn listed(servers: &[ChatToolServer]) -> Vec<(&str, Stands)> {
    servers.iter().map(|server| (server.name.as_str(), server.stands.clone())).collect()
}

#[test]
fn a_chat_has_the_hubs_servers_its_project_has_by_the_persons_names_and_its_clis_by_theirs() {
    let hub = vec![
        named("t-1", "runbooks"),
        named("t-2", "Linear (Northwind)"),
        named("t-3", "Docs"),
        needing_sign_in("t-4", "Notion"),
        named("t-5", "Mail"),
        needing_sign_in("t-6", "Sentry"),
        named("t-7", "Figma (Northwind)"),
    ];
    let theirs = ["t-1", "t-2", "t-3", "t-4", "t-5"];
    let agents = vec![
        said("zebra", None, ServerState::NeedsSignIn),
        ToolServerState { tools: Some(3), ..said("Browser", None, ServerState::Connected) },
        ToolServerState { tools: Some(1), ..said("Linear_Northwind", Some("t-2"), ServerState::Connected) },
        ToolServerState { error: Some("refused".into()), ..said("runbooks", Some("t-1"), ServerState::Failed) },
        said("Notes", Some("t-4"), ServerState::Connected),
        said("Mail", Some("t-5"), ServerState::Unknown),
        said("Old_one", Some("t-9"), ServerState::Connected),
        said("Figma_Northwind", Some("t-7"), ServerState::Connected),
    ];

    let held = held_with(hub, &theirs, Some(agents));
    let servers = ChatToolServers::of(&held, &chat(true), None, ReloadRequest::Known).unwrap();

    assert_eq!(
        listed(&servers.hubs),
        [
            ("Docs", Stands::NotConnected),
            ("Linear (Northwind)", Stands::Tools(1)),
            ("Mail", Stands::NotSaid),
            ("Notion", Stands::NeedsSignIn { server: "t-4".into(), wanted: SignInFor::Use, sign_in: None }),
            ("runbooks", Stands::CantBeReached { why: Some("refused".into()) }),
            ("Figma (Northwind)", Stands::Removed),
            ("Old_one", Stands::Removed),
        ],
        "by which they are, so one renamed since is itself, and a sign-in is the record's to say. Another project's \
         isn't there, but for one the agent still has, which is removed as one the hub no longer has is"
    );
    assert_eq!(servers.hubs[0].said(), "Docs, Connects when idle");
    let OwnToolServers::Listed(own) = &servers.own else { panic!("{servers:?}") };
    assert_eq!(listed(own), [("Browser", Stands::Tools(3)), ("zebra", Stands::SignInFromItsCli)]);
    assert!(servers.needs_sign_in());
    assert_eq!(servers.said(), "MCP servers, Notion needs you to sign in");
}

#[test]
fn one_the_hub_says_nothing_this_build_knows_of_says_what_the_agent_does() {
    let stands = |connects_again| {
        let said = said("Docs", Some("t-1"), ServerState::Connected);
        let agents = vec![ToolServerState { tools: Some(2), connects_again, ..said }];
        let held = held(vec![named("t-1", "Docs")], Some(agents));
        let servers = ChatToolServers::of(&held, &chat(true), None, ReloadRequest::Known).unwrap();
        servers.hubs[0].stands.clone()
    };

    assert_eq!(stands(None), Stands::Tools(2));
    assert_eq!(stands(Some(ConnectsAgain::Unknown)), Stands::Tools(2));
}

#[test]
fn one_the_agent_is_to_connect_to_again_once_its_turn_ends_says_so_unless_its_to_be_signed_in_to() {
    let says = |server: ToolServer, said: ToolServerState| {
        let said = ToolServerState { connects_again: Some(ConnectsAgain::WhenItsTurnEnds), ..said };
        let held = held(vec![server], Some(vec![said]));
        let servers = ChatToolServers::of(&held, &chat(true), None, ReloadRequest::Known).unwrap();
        let row = &servers.hubs[0];
        (row.said(), row.stands.tone())
    };
    let failed = ToolServerState { error: Some("refused".into()), ..said("Docs", Some("t-1"), ServerState::Failed) };
    let connected = said("Docs", Some("t-1"), ServerState::Connected);

    assert_eq!(says(named("t-1", "Docs"), failed.clone()), ("Docs, Connects after this turn".into(), Tone::Coming));
    assert_eq!(says(named("t-1", "Docs"), connected), ("Docs, Updates after this turn".into(), Tone::Coming));
    let needing = says(needing_sign_in("t-1", "Docs"), failed);
    assert_eq!(needing, ("Docs, Needs you to sign in".into(), Tone::Problem));
}

#[test]
fn one_of_the_hubs_that_only_the_agent_says_to_sign_in_to_cant_be_reached_and_one_of_the_clis_never_needs_you() {
    let agents = vec![said("Docs", Some("t-1"), ServerState::NeedsSignIn), said("own", None, ServerState::NeedsSignIn)];

    let servers =
        ChatToolServers::of(&held(vec![named("t-1", "Docs")], Some(agents)), &chat(true), None, ReloadRequest::Known)
            .unwrap();

    assert_eq!(listed(&servers.hubs), [("Docs", Stands::CantBeReached { why: None })]);
    assert!(!servers.needs_sign_in());
    assert_eq!(servers.said(), "MCP servers");
}

#[test]
fn one_that_wants_more_access_is_signed_in_to_again_for_it() {
    let wanting = |id, name: &str| ToolServer {
        name: ToolServerName::stored(name.into()),
        ..fixtures::tool_server_wanting_more_access(id)
    };
    let hub = vec![wanting("t-1", "Linear"), needing_sign_in("t-2", "Notion"), wanting("t-3", "Docs")];
    let agents = vec![ToolServerState { tools: Some(14), ..said("Linear", Some("t-1"), ServerState::Connected) }];
    let held = held(hub, Some(agents));
    let linear = |stands: Option<SignInStands>| {
        let sign_in = stands.map(|stands| SignIn { to: "t-1".into(), stands });
        let servers = ChatToolServers::of(&held, &chat(true), sign_in.as_ref(), ReloadRequest::Known).unwrap();
        assert!(servers.needs_sign_in());
        assert_eq!(servers.said(), "MCP servers, Notion needs you to sign in, Docs, Linear want more access");
        let stands = &servers.hubs[1].stands;
        (stands.words(), stands.why().map(str::to_owned), stands.to_sign_in_to().is_some())
    };
    let again = || Some("Needs you to sign in again".to_owned());

    assert_eq!(linear(None), (again(), Some("Wants more access".into()), true));
    assert_eq!(linear(Some(under_way())), (Some("Signing in".into()), None, false));
    assert_eq!(linear(Some(came_to_nothing())), (again(), Some("It was refused".into()), true));
}

#[test]
fn only_a_sign_in_thats_gone_or_wants_more_access_is_the_persons_to_do() {
    let wanted = |status| SignInFor::of(&ToolServerAuth::SignIn { status });

    assert_eq!(wanted(ToolSignInStatus::NeedsSignIn), Some(SignInFor::Use));
    assert_eq!(wanted(ToolSignInStatus::NeedsMoreAccess), Some(SignInFor::MoreAccess));
    assert_eq!(wanted(ToolSignInStatus::Works), None);
    assert_eq!(wanted(ToolSignInStatus::Unknown), None, "a newer hub's");
    assert_eq!([SignInFor::of(&ToolServerAuth::Neither), SignInFor::of(&ToolServerAuth::Unknown)], [None, None]);
}

fn under_way() -> SignInStands {
    SignInStands::UnderWay { id: "attempt".into(), can_reopen: true }
}

fn came_to_nothing() -> SignInStands {
    SignInStands::CameToNothing("It was refused".into())
}

#[test]
fn a_sign_in_in_progress_keeps_the_card_interactive_even_with_no_other_servers() {
    let hub = held(vec![needing_sign_in("t-1", "Linear")], None);
    let sign_in = SignIn { to: "t-1".into(), stands: under_way() };

    let servers = ChatToolServers::of(&hub, &chat(true), Some(&sign_in), ReloadRequest::Known).unwrap();

    assert!(servers.offers());
    assert_eq!(servers.hubs[0].stands.to_sign_in_to(), None, "the current attempt can be cancelled");
}

#[test]
fn a_sign_in_is_said_of_the_server_its_to_while_the_hubs_record_says_it_needs_one() {
    let hub =
        held(vec![needing_sign_in("t-1", "Linear"), needing_sign_in("t-2", "Notion"), named("t-3", "Docs")], None);
    let of = |to: &str, stands| {
        let servers =
            ChatToolServers::of(&hub, &chat(true), Some(&SignIn { to: to.into(), stands }), ReloadRequest::Known)
                .unwrap();
        assert_eq!(servers.said(), "MCP servers, Linear, Notion need you to sign in");
        let said = |server: &ChatToolServer| {
            let offered = server.stands.to_sign_in_to().is_some();
            (server.stands.words(), server.stands.why().map(str::to_owned), offered)
        };
        servers.hubs.iter().map(said).collect::<Vec<_>>()
    };
    let needs = || (Some("Needs you to sign in".to_owned()), None, true);
    let nothing = || (None, None, false);

    assert_eq!(
        of("t-2", under_way()),
        [nothing(), needs(), (Some("Signing in".into()), None, false)],
        "in the order of their names"
    );
    assert_eq!(of("t-2", came_to_nothing()), [nothing(), needs(), (needs().0, Some("It was refused".into()), true)]);
    assert_eq!(of("t-3", under_way()), [nothing(), needs(), needs()], "one that works");
    assert_eq!(of("t-9", came_to_nothing()), [nothing(), needs(), needs()]);
}

#[test]
fn a_chat_whose_agent_hasnt_said_has_the_hubs_with_nothing_said_of_them() {
    let unsaid = |says| {
        ChatToolServers::of(&held(vec![named("t-1", "Docs")], None), &chat(says), None, ReloadRequest::Known).unwrap()
    };

    assert_eq!(listed(&unsaid(true).hubs), [("Docs", Stands::NotSaid)]);
    assert_eq!(unsaid(true).own, OwnToolServers::NotKnown);
    assert_eq!(listed(&unsaid(false).hubs), [("Docs", Stands::NotSaid)]);
    assert_eq!(unsaid(false).own, OwnToolServers::NeverSaid);

    let nothing = |said| ChatToolServers::of(&held(Vec::new(), said), &chat(true), None, ReloadRequest::Known);
    assert_eq!(nothing(None), None);
    assert_eq!(nothing(Some(Vec::new())), None);
    let own = nothing(Some(vec![said("own", None, ServerState::Starting)])).unwrap();
    assert_eq!((own.hubs, own.own != OwnToolServers::NotKnown), (Vec::new(), true));
}

#[test]
fn each_state_is_said_in_a_few_words_and_only_whats_in_the_way_is_a_problem() {
    let to_sign_in_to = |sign_in| Stands::NeedsSignIn { server: "t-1".into(), wanted: SignInFor::Use, sign_in };
    let of = |state, tools| Stands::of_the_clis(&ToolServerState { tools, ..said("own", None, state) });
    let cases = [
        (of(ServerState::Connected, Some(1)), Some("1 tool"), Tone::Plain),
        (of(ServerState::Connected, Some(0)), Some("0 tools"), Tone::Plain),
        (of(ServerState::Connected, None), Some("Connected"), Tone::Plain),
        (of(ServerState::Starting, None), Some("Connecting…"), Tone::Coming),
        (of(ServerState::NeedsSignIn, None), Some("Sign in from its CLI"), Tone::Problem),
        (of(ServerState::Failed, None), Some("Couldn’t connect"), Tone::Problem),
        (of(ServerState::Disabled, None), Some("Turned off"), Tone::Plain),
        (of(ServerState::Unknown, None), None, Tone::Plain),
        (to_sign_in_to(None), Some("Needs you to sign in"), Tone::Problem),
        (to_sign_in_to(Some(under_way())), Some("Signing in"), Tone::Coming),
        (to_sign_in_to(Some(came_to_nothing())), Some("Needs you to sign in"), Tone::Problem),
        (Stands::NotConnected, Some("Connects when idle"), Tone::Coming),
        (Stands::Removed, Some("Removed"), Tone::Plain),
    ];

    for (stands, words, tone) in cases {
        assert_eq!((stands.words().as_deref(), stands.tone()), (words, tone), "{stands:?}");
    }
}

#[test]
fn a_server_is_shown_by_the_persons_name_for_it_as_the_hub_has_it_now() {
    let hub = [named("t-1", "Linear (Northwind)"), named("t-2", "Docs"), named("t-3", "Linear Northwind")];
    let (project, another) = (listing("r", &["t-1", "t-2"]), listing("r2", &["t-2", "t-3"]));
    let names = ToolServerNames::of(&hub, Some(&project), None);
    let shown = |server: &str| names.shown(&server.into()).to_string();

    assert_eq!(shown("Linear_Northwind"), "Linear (Northwind)", "its project's, and not another's that agents call so");
    assert_eq!(shown("Docs"), "Docs");
    assert_eq!(shown("linear_northwind"), "linear_northwind", "another, since agents are given its case");
    assert_eq!(shown("github"), "github");
    let of_another = ToolServerNames::of(&hub, Some(&another), None);
    assert_eq!(of_another.shown(&"Linear_Northwind".into()), "Linear Northwind");
    assert_eq!(of_another.shown(&"Docs".into()), "Docs", "one both projects have");
    let of_an_older_hubs = ToolServerNames::of(&hub[..2], Some(&fixtures::project("r")), None);
    assert_eq!(
        of_an_older_hubs.shown(&"Linear_Northwind".into()),
        "Linear (Northwind)",
        "which lists none, so has each"
    );
    let not_known = ToolServerNames::of(&hub, None, None);
    assert_eq!(not_known.shown(&"Docs".into()), "Docs", "as its agent calls it, while its project isn't known");
    assert_eq!(not_known.shown(&"Linear_Northwind".into()), "Linear_Northwind");
}

#[test]
fn a_server_the_run_says_it_has_is_shown_as_the_one_its_worker_says_it_is() {
    let hub = vec![named("t-1", "Linear (Northwind)"), named("t-2", "Docs!")];
    let agents = vec![
        said("Linear", Some("t-1"), ServerState::Connected),
        said("Docs", None, ServerState::Connected),
        said("Old_one", Some("t-9"), ServerState::Connected),
    ];
    let names = held(hub.clone(), Some(agents)).tool_server_names(&chat(true));
    let shown = |server: &str| names.shown(&server.into()).to_string();

    assert_eq!(shown("Linear"), "Linear (Northwind)", "as it was called as the agent started");
    assert_eq!(shown("Docs"), "Docs", "the CLI's server");
    assert_eq!(shown("Old_one"), "Old_one", "removed since");
    assert_eq!(shown("Linear_Northwind"), "Linear (Northwind)", "not said, so as agents are given it now");
    let before = held(hub, None).tool_server_names(&chat(true));
    assert_eq!(before.shown(&"Docs".into()), "Docs!", "before the run has said");
}

#[test]
fn a_servers_origin_is_independent_of_its_name_and_its_tools_are_only_available_while_connected() {
    use protocol::capability::setup::{BuiltInServer, ServerTool};

    use super::ChatServerId;

    let mut built_in = said("browser", None, ServerState::Connected);
    built_in.built_in = Some(BuiltInServer::Browser);
    built_in.catalog = [ServerTool::named("snapshot").unwrap()].into();
    built_in.tools = Some(1);
    let mut saved = said("design", Some("t"), ServerState::Connected);
    saved.catalog = built_in.catalog.clone();
    saved.tools = Some(1);
    let mut cli = said("roundhouse", None, ServerState::Disabled);
    cli.catalog = built_in.catalog.clone();
    let held = held(vec![named("t", "Renamed")], Some(vec![cli, saved, built_in]));
    let servers = ChatToolServers::of(&held, &chat(true), None, ReloadRequest::Known).unwrap();

    assert_eq!(listed(&servers.built_in), [("browser", Stands::Tools(1))]);
    let browser = servers.server(&ChatServerId::BuiltIn(BuiltInServer::Browser)).unwrap();
    assert_eq!(browser.catalog[0].name, "snapshot");
    let saved = servers.server(&ChatServerId::Saved("t".into())).unwrap();
    assert_eq!(saved.name, "Renamed");
    assert_eq!(saved.catalog, browser.catalog);
    let cli = servers.server(&ChatServerId::Cli("roundhouse".into())).unwrap();
    assert!(cli.catalog.is_empty());
    assert!(servers.offers());
    assert!(servers.each_said().starts_with("browser, 1 tool. Renamed, 1 tool. roundhouse,"));
}

#[test]
fn an_open_list_only_waits_for_the_next_turn_when_the_agent_says_so() {
    let waiting = |state, lists_tools, tools| {
        let server = ToolServerState { lists_tools, tools, ..said("docs", Some("t"), state) };
        let records = held(vec![named("t", "Docs")], Some(vec![server]));
        let servers = ChatToolServers::of(&records, &chat(true), None, ReloadRequest::Known).unwrap();
        servers.hubs[0].waiting_for_tools
    };
    let next = Some(ListsTools::NextTurn);
    assert_eq!(waiting(ServerState::Starting, None, None), Some(WaitingForTools::Reconnecting));
    assert_eq!(waiting(ServerState::Connected, next, None), Some(WaitingForTools::NextTurn));
    assert_eq!(waiting(ServerState::Connected, None, None), None);
    assert_eq!(waiting(ServerState::Connected, Some(ListsTools::Unknown), None), None);
    assert_eq!(waiting(ServerState::Connected, next, Some(0)), None);
    assert_eq!(waiting(ServerState::Failed, next, None), None);
}
