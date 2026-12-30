use std::collections::BTreeSet;

use protocol::capability::setup::{ConnectsAgain, ServerState, Taken, ToolServerChanges, ToolServerState};
use protocol::capability::{Capabilities, Claimed};
use protocol::client::tool_servers::ToolServerEdit;
use protocol::model::{RunId, ToolServerId};

use super::{HadServers, Running, Stands};
use crate::store::tests::open_in;
use crate::tool_servers::tests::{again, edit, signed_in};
use crate::tool_servers::{ServersAsSent, ToolServers};

const RUN: RunId = RunId::new(1);

/// The same server at launch, after signing in again, then with a different tool list.
/// The tests of `ServersAsSent` cover which edits change each.
fn versions() -> [ServersAsSent; 3] {
    let dir = tempfile::tempdir().unwrap();
    let servers = ToolServers::new(open_in(dir.path()).into(), dir.path());
    let now = || servers.sent().borrow().as_sent().clone();
    signed_in(&servers, "t", "Linear");
    let first = now();
    again(&servers, "t").unwrap();
    let signed_in = now();
    let url = Some("https://mcp.example.com/mcp?tools=some".into());
    servers.edit(ToolServerEdit { url, ..edit("t") }).unwrap();
    [first, signed_in, now()]
}

fn reconnects() -> Running {
    let mut claims = Capabilities::default();
    claims.setup.tool_servers = Some(Claimed {});
    claims.setup.tool_server_reconnect = Some(Claimed {});
    Running { claims, stands: Stands { on_a_turn: false, in_the_background: false } }
}

fn reloads() -> Running {
    let mut run = reconnects();
    run.claims.setup.tool_server_reload = Some(Claimed {});
    run
}

fn says(state: ServerState) -> ToolServerState {
    ToolServerState { hubs: Some("t".into()), ..ToolServerState::new("Linear".into(), state) }
}

fn asks(had: &mut HadServers, now: &ServersAsSent, said: &[ToolServerState], running: &Running) -> usize {
    let due = had.take(had.look(now, said, running)).reconnects;
    for (id, _) in &due {
        had.has_had(id, now.of(id).unwrap().clone());
    }
    due.len()
}

#[test]
fn an_edit_waits_for_the_turn_to_end_only_if_the_run_needs_it_and_can_take_it() {
    let [first, signed_in, tools] = versions();
    let mut neither = reconnects();
    neither.claims.setup.tool_server_reconnect = None;
    for (state, mut run, after_sign_in, after_tool_change) in [
        (ServerState::Failed, reloads(), true, true),
        (ServerState::NeedsSignIn, reconnects(), true, true),
        (ServerState::Failed, neither, false, false),
        (ServerState::Connected, reloads(), false, true),
        (ServerState::Connected, reconnects(), false, false),
    ] {
        let mut had = HadServers::launched(RUN, first.clone());
        for (now, expected) in [(&first, false), (&signed_in, after_sign_in), (&tools, after_tool_change)] {
            let mut said = [says(state)];
            run.stands.on_a_turn = true;
            let looked = had.look(now, &said, &run);
            looked.mark(&mut said);
            assert_eq!(said[0].connects_again, expected.then_some(ConnectsAgain::WhenItsTurnEnds));
            assert!(had.take(looked).reconnects.is_empty());

            run.stands.on_a_turn = false;
            had.look(now, &said, &run).mark(&mut said);
            assert_eq!(said[0].connects_again, None);
            assert_eq!(asks(&mut had, now, &said, &run), usize::from(expected), "{state:?}");
            assert_eq!(asks(&mut had, now, &said, &run), 0);
        }
    }
}

#[test]
fn a_server_counts_as_had_only_once_its_ask_reaches_the_agent() {
    let [first, _, tools] = versions();
    let mut had = HadServers::launched(RUN, first);
    let said = [says(ServerState::Connected)];
    assert_eq!(had.take(had.look(&tools, &said, &reloads())).reconnects.len(), 1);
    assert_eq!(asks(&mut had, &tools, &said, &reloads()), 1, "asked again");
    assert_eq!(asks(&mut had, &tools, &said, &reloads()), 0, "once delivered");
}

#[test]
fn a_connected_run_that_cant_reload_already_uses_the_changed_server_if_it_later_fails() {
    let [first, signed_in, tools] = versions();
    let mut had = HadServers::launched(RUN, first);
    let run = reconnects();
    for now in [signed_in, tools] {
        assert_eq!(asks(&mut had, &now, &[says(ServerState::Connected)], &run), 0);
        assert_eq!(asks(&mut had, &now, &[says(ServerState::Failed)], &run), 0);
    }
}

#[test]
fn only_a_settled_server_the_hub_supplies_can_be_asked_for() {
    let [first, _, now] = versions();
    let mut had = HadServers::launched(RUN, first);
    let mut other = says(ServerState::Failed);
    other.hubs = Some("u".into());
    let local = ToolServerState { hubs: None, ..says(ServerState::Failed) };
    let ignored = [local, other, says(ServerState::Unknown), says(ServerState::Starting), says(ServerState::Disabled)];
    assert_eq!(asks(&mut had, &now, &ignored, &reloads()), 0);
    let failed = [says(ServerState::Failed)];
    assert_eq!(asks(&mut had, &ServersAsSent::default(), &failed, &reloads()), 0);
    assert_eq!(asks(&mut had, &now, &failed, &reloads()), 1);
}

fn set_due(had: &mut HadServers, now: &ServersAsSent, run: &Running) -> Option<BTreeSet<ToolServerId>> {
    had.take(had.look(now, &[], run)).set
}

fn taking(taken: Taken) -> Running {
    let mut run = reloads();
    run.claims.setup.tool_server_changes = Some(ToolServerChanges { taken });
    run
}

#[test]
fn a_run_from_an_earlier_hub_can_retry_a_failed_server_but_is_never_given_a_set() {
    let [now, ..] = versions();
    let run = taking(Taken::AtOnce);
    for (state, expected) in [(ServerState::Failed, 1), (ServerState::Connected, 0)] {
        let mut had = HadServers::not_known(RUN);
        assert_eq!(set_due(&mut had, &now, &run), None);
        assert_eq!(asks(&mut had, &now, &[says(state)], &run), expected);
        assert_eq!(asks(&mut had, &now, &[says(state)], &run), 0);
    }
}

#[test]
fn a_run_takes_additions_and_removals_when_its_claim_allows() {
    let [one, ..] = versions();
    let none = ServersAsSent::default();
    for (taken, expected) in [
        (Taken::AtOnce, [true, true, true]),
        (Taken::BetweenTurns, [false, true, true]),
        (Taken::WhenIdle, [false, false, true]),
        (Taken::Unknown, [false, false, false]),
    ] {
        let mut run = taking(taken);
        for ((on_a_turn, in_the_background), due) in
            [(true, false), (false, true), (false, false)].into_iter().zip(expected)
        {
            run.stands = Stands { on_a_turn, in_the_background };
            let mut had = HadServers::launched(RUN, none.clone());
            assert_eq!(set_due(&mut had, &none, &run), None);
            assert_eq!(set_due(&mut had, &one, &run), due.then(|| one.ids()), "{taken:?}");
            let mut had = HadServers::launched(RUN, one.clone());
            assert_eq!(set_due(&mut had, &none, &run), due.then(BTreeSet::new), "{taken:?}");
        }
    }
}

#[test]
fn a_set_is_given_once_and_had_once_the_agent_is_asked() {
    let [now, ..] = versions();
    let mut had = HadServers::launched(RUN, ServersAsSent::default());
    let run = taking(Taken::AtOnce);
    let set = set_due(&mut had, &now, &run).unwrap();
    assert_eq!(set_due(&mut had, &now, &run), None, "while it's being given");
    had.given(&set, None);
    assert_eq!(set_due(&mut had, &now, &run), Some(set.clone()), "it didn't reach the agent");
    had.given(&set, Some(&now));
    assert_eq!(set_due(&mut had, &now, &run), None, "it has it");
    assert_eq!(asks(&mut had, &now, &[says(ServerState::Failed)], &run), 0);
}
