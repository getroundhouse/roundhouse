use std::collections::BTreeSet;

use protocol::capability::setup::{ConnectsAgain, ServerState, Taken, ToolServerChanges, ToolServerState};
use protocol::capability::{Capabilities, Claimed};
use protocol::client::tool_servers::ToolServerEdit;
use protocol::model::{RunId, ToolServerAuthEdit, ToolServerId, ToolServerKey};

use super::{HadServers, Running};
use crate::session::commands::Stands;
use crate::store::tests::open_in;
use crate::tool_servers::tests::{again, edit, named, signed_in, with_key};
use crate::tool_servers::{ServersAsSent, ToolServers};

const RUN: RunId = RunId::new(1);
const URL: &str = "https://mcp.example.com/mcp";
const ELSEWHERE: &str = "https://eu.mcp.example.com/mcp";

struct Servers {
    servers: ToolServers,
    _dir: tempfile::TempDir,
}

impl Servers {
    /// Holds one tool server with a key, which can't be told apart from a sign-in here.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let servers = ToolServers::new(open_in(dir.path()).into(), dir.path());
        servers.add(with_key("t", "Linear", "made-up")).unwrap();
        Self { servers, _dir: dir }
    }

    fn now(&self) -> ServersAsSent {
        self.servers.sent().borrow().as_sent().clone()
    }

    fn after(&self, asked: ToolServerEdit) -> ServersAsSent {
        self.servers.edit(asked).unwrap();
        self.now()
    }

    fn another_key(&self) -> ServersAsSent {
        self.after(keyed("another", URL))
    }

    fn queried(&self) -> ServersAsSent {
        self.after(ToolServerEdit { url: Some(format!("{URL}?tools=some")), ..edit("t") })
    }

    fn moved(&self) -> ServersAsSent {
        self.after(ToolServerEdit { url: Some(ELSEWHERE.into()), ..keyed("another", ELSEWHERE) })
    }
}

fn keyed(key: &str, url: &str) -> ToolServerEdit {
    let key = Some(ToolServerKey::new(key));
    let auth = ToolServerAuthEdit::Key { header: "Authorization".into(), key, url: url.into() };
    ToolServerEdit { auth: Some(auth), ..edit("t") }
}

fn anyway(edit: ToolServerEdit) -> ToolServerEdit {
    ToolServerEdit { saved_anyway: true, ..edit }
}

fn claims(reconnects: bool, reloads: bool) -> Capabilities {
    let mut claims = Capabilities::default();
    claims.setup.tool_servers = Some(Claimed {});
    claims.setup.tool_server_reconnect = reconnects.then_some(Claimed {});
    claims.setup.tool_server_reload = reloads.then_some(Claimed {});
    claims
}

fn running(claims: Capabilities, on_a_turn: bool) -> Running {
    Running { claims, stands: Stands { on_a_turn, in_the_background: false } }
}

/// Claude's between turns.
fn idle() -> Running {
    running(claims(true, true), false)
}

fn taking(taken: Taken, on_a_turn: bool, in_the_background: bool) -> Running {
    let mut claims = claims(true, true);
    claims.setup.tool_server_changes = Some(ToolServerChanges { taken });
    Running { claims, stands: Stands { on_a_turn, in_the_background } }
}

fn set_due(had: &mut HadServers, now: &ServersAsSent, running: &Running) -> Option<BTreeSet<ToolServerId>> {
    let looked = had.look(now, &says(ServerState::Connected), running);
    had.take(looked).set
}

fn says(state: ServerState) -> Vec<ToolServerState> {
    let (name, hubs) = ("Linear".into(), Some("t".into()));
    vec![ToolServerState { name, hubs, state, error: None, tools: None, connects_again: None }]
}

fn asks(had: &mut HadServers, now: &ServersAsSent, said: &[ToolServerState], running: &Running) -> usize {
    let due = undelivered(had, now, said, running);
    for (id, _) in &due {
        had.has_had(id, now.of(id).unwrap().clone());
    }
    due.len()
}

fn undelivered(
    had: &mut HadServers,
    now: &ServersAsSent,
    said: &[ToolServerState],
    running: &Running,
) -> Vec<(ToolServerId, ToolServerState)> {
    let looked = had.look(now, said, running);
    had.take(looked).reconnects
}

fn waits(had: &HadServers, now: &ServersAsSent, said: &[ToolServerState], running: &Running) -> usize {
    let (mut said, looked) = (said.to_vec(), had.look(now, said, running));
    for said in &mut said {
        said.connects_again = Some(ConnectsAgain::Unknown);
    }
    looked.mark(&mut said);
    said.iter().filter(|said| said.connects_again == Some(ConnectsAgain::WhenItsTurnEnds)).count()
}

#[test]
fn a_run_is_asked_now_unless_its_on_a_turn() {
    for (on_a_turn, expected) in [(true, false), (false, true)] {
        assert_eq!(running(Capabilities::default(), on_a_turn).is_asked_now(), expected);
    }
}

/// What changed, how the run stands and what it claims decide whether a run that had the server as it was added is
/// asked once it's on no turn, which is what it waits for while it's on one.
#[test]
fn what_changed_how_the_run_stands_and_what_it_claims_decide_whether_its_asked() {
    const CLAUDE: (bool, bool) = (true, true);
    const CODEX: (bool, bool) = (true, false);
    const ANTIGRAVITY: (bool, bool) = (false, false);
    type Edit = fn(&Servers) -> ServersAsSent;
    let renamed: Edit = |servers| servers.after(named("t", "Sentry"));
    let saved_anyway: Edit = |servers| servers.after(anyway(keyed("another", URL)));
    let moved_anyway: Edit = |servers| {
        let moving = ToolServerEdit { url: Some(ELSEWHERE.into()), ..keyed("another", ELSEWHERE) };
        servers.after(anyway(moving))
    };
    let edits: [(&str, Edit, [bool; 5]); 6] = [
        ("its name", renamed, [false; 5]),
        ("its key", Servers::another_key, [true, true, false, false, false]),
        ("its query", Servers::queried, [true, true, false, true, false]),
        ("where it is", Servers::moved, [true, true, false, true, false]),
        ("its key, anyway", saved_anyway, [true, true, false, true, false]),
        ("where it is, anyway", moved_anyway, [true, true, false, true, false]),
    ];
    let runs = [
        (ServerState::Failed, CLAUDE),
        (ServerState::NeedsSignIn, CODEX),
        (ServerState::Failed, ANTIGRAVITY),
        (ServerState::Connected, CLAUDE),
        (ServerState::Connected, CODEX),
    ];
    for (edited, edit, expected) in edits {
        for ((state, (reconnects, reloads)), expected) in runs.into_iter().zip(expected) {
            let case = format!("{edited}, {state:?}, reconnects: {reconnects}, reloads: {reloads}");
            let servers = Servers::new();
            let mut had = HadServers::launched(RUN, servers.now());
            let said = says(state);
            let now = edit(&servers);
            let on_a_turn = running(claims(reconnects, reloads), true);
            let idle = running(claims(reconnects, reloads), false);
            let expected = usize::from(expected);

            assert_eq!(waits(&had, &now, &said, &on_a_turn), expected, "on a turn: {case}");
            assert_eq!(asks(&mut had, &now, &said, &on_a_turn), 0, "on a turn: {case}");
            assert_eq!(waits(&had, &now, &said, &idle), 0, "{case}");
            assert_eq!(asks(&mut had, &now, &said, &idle), expected, "{case}");
            assert_eq!(asks(&mut had, &now, &said, &idle), 0, "once: {case}");
            assert_eq!(waits(&had, &now, &said, &on_a_turn), 0, "once: {case}");
        }
    }
}

/// An ask that didn't reach the agent is asked for again, as a person's Reload is, and once one has, not again.
#[test]
fn a_server_counts_as_had_only_once_its_ask_reaches_the_agent() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let said = says(ServerState::Connected);
    let moved = servers.moved();

    assert_eq!(undelivered(&mut had, &moved, &said, &idle()).len(), 1);
    assert_eq!(undelivered(&mut had, &moved, &said, &idle()).len(), 1, "asked again");
    assert_eq!(asks(&mut had, &moved, &said, &idle()), 1);
    assert_eq!(asks(&mut had, &moved, &said, &idle()), 0, "once it's delivered");
}

#[test]
fn what_waits_for_a_turns_end_is_asked_once_then_whatever_else_changed_meanwhile() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let said = says(ServerState::Connected);
    let on_a_turn = running(claims(true, true), true);

    assert_eq!(asks(&mut had, &servers.queried(), &said, &on_a_turn), 0);
    assert_eq!(asks(&mut had, &servers.another_key(), &said, &on_a_turn), 0);
    assert_eq!(asks(&mut had, &servers.now(), &said, &idle()), 1);
    assert_eq!(asks(&mut had, &servers.now(), &said, &idle()), 0);

    let queried_back = servers.after(ToolServerEdit { url: Some(URL.into()), ..edit("t") });
    assert_eq!(asks(&mut had, &queried_back, &said, &on_a_turn), 0);
    assert_eq!(asks(&mut had, &servers.queried(), &said, &idle()), 0, "it's as the run had it again");
}

/// Its calls have each already, so it's had, and one that fails afterwards failed with it.
#[test]
fn what_a_connected_run_has_by_its_calls_isnt_asked_for_once_it_fails() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let codex = running(claims(true, false), false);

    for now in [servers.another_key(), servers.queried(), servers.moved()] {
        assert_eq!(asks(&mut had, &now, &says(ServerState::Connected), &codex), 0);
        assert_eq!(asks(&mut had, &now, &says(ServerState::Failed), &codex), 0);
    }
}

/// Nothing is known of a run carried on with from an earlier hub. A failed server is asked for once more, and one
/// that's connected has its calls go as the server is.
#[test]
fn a_run_nothing_is_known_of_is_asked_for_a_failed_server_alone() {
    for (state, expected) in [(ServerState::Failed, 1), (ServerState::Connected, 0)] {
        let servers = Servers::new();
        let now = servers.moved();
        let mut had = HadServers::not_known(RUN);
        let said = says(state);

        assert_eq!(asks(&mut had, &now, &said, &idle()), expected, "{state:?}");
        assert_eq!(asks(&mut had, &now, &said, &idle()), 0, "once: {state:?}");
    }
}

#[test]
fn a_server_that_hasnt_settled_or_is_turned_off_waits_until_it_says_otherwise() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let now = servers.queried();

    assert_eq!(asks(&mut had, &now, &[], &idle()), 0);
    for state in [ServerState::Unknown, ServerState::Starting, ServerState::Disabled] {
        assert_eq!(asks(&mut had, &now, &says(state), &idle()), 0, "{state:?}");
    }
    assert_eq!(asks(&mut had, &now, &says(ServerState::Failed), &idle()), 1, "once it says it failed");
}

#[test]
fn a_server_thats_the_clis_own_isnt_asked_for_whatever_its_called() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let own = says(ServerState::Failed).into_iter().map(|said| ToolServerState { hubs: None, ..said });
    let own: Vec<_> = own.collect();

    assert_eq!(asks(&mut had, &servers.queried(), &own, &idle()), 0);
}

#[test]
fn a_failed_server_is_asked_for_once_for_each_sign_in_and_not_while_it_needs_one() {
    let dir = tempfile::tempdir().unwrap();
    let servers = ToolServers::new(open_in(dir.path()).into(), dir.path());
    let now = || servers.sent().borrow().as_sent().clone();
    let failed = says(ServerState::Failed);
    signed_in(&servers, "t", "Linear");
    let mut had = HadServers::launched(RUN, now());

    assert_eq!(asks(&mut had, &now(), &failed, &idle()), 0, "as it launched, and as it's renewed");
    assert_eq!(asks(&mut had, &ServersAsSent::default(), &failed, &idle()), 0, "it's removed, or needs signing in to");
    again(&servers, "t").unwrap();
    assert_eq!(asks(&mut had, &now(), &failed, &idle()), 1);
    assert_eq!(asks(&mut had, &now(), &failed, &idle()), 0, "asked once");
}

/// Taking a set can end a turn or what runs in the background, which each agent's claim says.
#[test]
fn a_run_is_given_the_hubs_servers_once_one_is_added_or_removed_when_its_claim_says_it_can_be() {
    let cases = [
        (Taken::AtOnce, [true, true, true]),
        (Taken::BetweenTurns, [false, true, true]),
        (Taken::WhenIdle, [false, false, true]),
        (Taken::Unknown, [false, false, false]),
    ];
    for (taken, expected) in cases {
        let stands = [taking(taken, true, false), taking(taken, false, true), taking(taken, false, false)];
        for (running, expected) in stands.iter().zip(expected) {
            let case = format!(
                "{taken:?}, on a turn: {}, in the background: {}",
                running.stands.on_a_turn, running.stands.in_the_background
            );
            let servers = Servers::new();
            let mut had = HadServers::launched(RUN, servers.now());
            assert_eq!(set_due(&mut had, &servers.now(), running), None, "as it launched: {case}");

            servers.servers.add(with_key("u", "Sentry", "made-up")).unwrap();
            let added = servers.now();
            assert_eq!(set_due(&mut had, &added, running).is_some(), expected, "added: {case}");

            servers.servers.remove(&"t".into()).unwrap();
            let removed = servers.now();
            let mut had = HadServers::launched(RUN, added);
            let set = set_due(&mut had, &removed, running);
            assert_eq!(set.clone().is_some(), expected, "removed: {case}");
            assert_eq!(set.is_some_and(|set| set == BTreeSet::from(["u".into()])), expected, "{case}");
        }
    }
}

/// A set isn't given again while its worker hasn't answered, and once the agent was asked, the run has it.
#[test]
fn a_set_is_given_once_and_had_once_the_agent_is_asked() {
    let servers = Servers::new();
    let mut had = HadServers::launched(RUN, servers.now());
    let claude = taking(Taken::AtOnce, true, false);
    servers.servers.add(with_key("u", "Sentry", "made-up")).unwrap();
    let now = servers.now();

    let set = set_due(&mut had, &now, &claude).unwrap();
    assert_eq!(set_due(&mut had, &now, &claude), None, "while it's being given");
    had.given(&set, None);
    assert_eq!(set_due(&mut had, &now, &claude), Some(set.clone()), "it didn't reach the agent");
    had.given(&set, Some(&now));
    assert_eq!(set_due(&mut had, &now, &claude), None, "it has it");
    assert_eq!(undelivered(&mut had, &now, &says(ServerState::Connected), &claude).len(), 0, "as it is");
}

/// Some agents stop what they're doing to take a set, so a run whose servers aren't known isn't given one.
#[test]
fn a_run_nothing_is_known_of_isnt_given_a_set() {
    let servers = Servers::new();
    let mut had = HadServers::not_known(RUN);

    assert_eq!(set_due(&mut had, &servers.now(), &taking(Taken::AtOnce, false, false)), None);
}
