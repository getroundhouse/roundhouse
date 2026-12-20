use protocol::capability::Control;
use protocol::capability::setup::ServerName;
use protocol::model::{RunId, Session};

use super::Stands;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reload {
    pub by: ReloadBy,
    pub offered: Offered,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReloadBy {
    /// The hub has the agent connect to it again, asked by the name the agent has it under.
    Connecting(ServerName),
    /// The chat's agent, the run named, is restarted, and the new run has every server of the hub's.
    Restarting(RunId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered {
    /// Connect sooner than the agent would by itself.
    ConnectNow,
    /// Try a failed connection again.
    Retry,
    /// Ask for fresh tools on a working connection.
    Reload,
}

/// A client finds out as the hub refuses the request, and keeps that for as long as it's connected to that hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReloadRequest {
    Known,
    UnknownToTheHub,
}

impl Reload {
    /// `server` is the name the agent has it under, where it has said.
    pub(super) fn of(
        session: &Session,
        server: Option<&ServerName>,
        stands: &Stands,
        request: ReloadRequest,
    ) -> Option<Self> {
        let run = session.agent_capabilities.as_ref()?;
        let offered = match stands {
            Stands::Tools(_) | Stands::Connected | Stands::WhenItsTurnEnds { connected: true } => Offered::Reload,
            Stands::WhenItsTurnEnds { connected: false } => Offered::ConnectNow,
            Stands::CantBeReached { .. } | Stands::SignInFromItsCli => Offered::Retry,
            // A restart gives the run every server, even on a hub without the reload request.
            Stands::NotConnected => {
                return Some(Self { by: ReloadBy::Restarting(run.run), offered: Offered::ConnectNow });
            }
            Stands::NotSaid | Stands::Starting | Stands::NeedsSignIn { .. } | Stands::TurnedOff | Stands::Removed => {
                return None;
            }
        };
        let server = server.filter(|_| request == ReloadRequest::Known)?;
        let control = match offered {
            Offered::Reload => Control::Reload { server: server.clone() },
            Offered::ConnectNow | Offered::Retry => Control::Reconnect { server: server.clone() },
        };
        control.allowed(&run.claims).then(|| Self { by: ReloadBy::Connecting(server.clone()), offered })
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::Claimed;
    use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
    use protocol::fixtures;
    use protocol::model::{RunCapabilities, RunId, SessionId};

    use super::super::tests::{held, named, needing_sign_in, said};
    use super::super::{ChatToolServer, ChatToolServers, OwnToolServers};
    use super::*;
    use crate::records::Snapshot;

    /// `reconnects` claims connecting to a server it isn't connected to, and `reloads` to one it is.
    fn chat(reconnects: bool, reloads: bool) -> Session {
        let mut claims = fixtures::claude_claims();
        claims.setup.tool_servers = Some(Claimed {});
        claims.setup.tool_server_reconnect = reconnects.then_some(Claimed {});
        claims.setup.tool_server_reload = reloads.then_some(Claimed {});
        let agent_capabilities = Some(RunCapabilities::new(RunId::new(1), claims));
        Session { id: SessionId::from("s"), agent_capabilities, ..fixtures::session("s") }
    }

    fn one_of_each() -> Snapshot {
        let hubs = vec![
            named("t-1", "Counted"),
            named("t-2", "Connected"),
            named("t-3", "Failed"),
            named("t-4", "Agent says sign in"),
            named("t-5", "Starting"),
            named("t-6", "Off"),
            named("t-7", "Unknown"),
            named("t-8", "Not launched with"),
            needing_sign_in("t-9", "Needs sign in"),
        ];
        let of = |id: &str, state| said(&format!("as-{id}"), Some(id), state);
        let agents = vec![
            ToolServerState { tools: Some(3), ..of("t-1", ServerState::Connected) },
            of("t-2", ServerState::Connected),
            of("t-3", ServerState::Failed),
            of("t-4", ServerState::NeedsSignIn),
            of("t-5", ServerState::Starting),
            of("t-6", ServerState::Disabled),
            of("t-7", ServerState::Unknown),
            of("t-9", ServerState::Failed),
            of("t-99", ServerState::Failed),
            said("own connected", None, ServerState::Connected),
            said("own failed", None, ServerState::Failed),
            said("own sign in", None, ServerState::NeedsSignIn),
        ];
        held(hubs, Some(agents))
    }

    fn rows(servers: ChatToolServers) -> Vec<ChatToolServer> {
        let OwnToolServers::Listed(own) = servers.own else { panic!("{servers:?}") };
        servers.hubs.into_iter().chain(own).collect()
    }

    fn of(records: &Snapshot, session: &Session, request: ReloadRequest) -> Vec<ChatToolServer> {
        rows(ChatToolServers::of(records, session, None, request).unwrap())
    }

    fn offering(session: &Session, request: ReloadRequest) -> Vec<(String, Offered)> {
        let offered = of(&one_of_each(), session, request).into_iter().filter_map(|row| row.reload);
        let by_name = |reload: Reload| match reload.by {
            ReloadBy::Connecting(server) => (server.to_string(), reload.offered),
            ReloadBy::Restarting(run) => (format!("restarting run {run}"), reload.offered),
        };
        offered.map(by_name).collect()
    }

    #[test]
    fn a_server_is_offered_as_the_run_claims_and_one_the_agent_doesnt_have_yet_always_is() {
        let reload = |name: &str| (name.to_string(), Offered::Reload);
        let retry = |name: &str| (name.to_string(), Offered::Retry);
        let restarting = ("restarting run 1".to_string(), Offered::ConnectNow);

        let known = |session: &Session| offering(session, ReloadRequest::Known);

        let claude = known(&chat(true, true));
        assert_eq!(
            claude,
            [
                retry("as-t-4"),
                reload("as-t-2"),
                reload("as-t-1"),
                retry("as-t-3"),
                restarting.clone(),
                reload("own connected"),
                retry("own failed"),
                retry("own sign in"),
            ],
            "by the names the agent has them under, in the order they're listed"
        );
        let codex = known(&chat(true, false));
        assert_eq!(codex, claude.into_iter().filter(|(_, how)| *how != Offered::Reload).collect::<Vec<_>>());
        let only_restarting = [restarting];
        assert_eq!(known(&chat(false, false)), only_restarting, "a run of an older build, or an agent that can't");
        let none_said = Session { agent_capabilities: None, ..chat(true, true) };
        assert_eq!(known(&none_said), [], "whatever its kind can do");
        let unknown = offering(&chat(true, true), ReloadRequest::UnknownToTheHub);
        assert_eq!(unknown, only_restarting, "whatever the run claims, but for a restart, which is another request");
    }

    #[test]
    fn while_a_change_waits_the_offer_depends_on_whether_the_server_is_connected() {
        let when_it_ends = |state, session: &Session| {
            let when = Some(ConnectsAgain::WhenItsTurnEnds);
            let said = ToolServerState { connects_again: when, ..said("as-t-1", Some("t-1"), state) };
            let records = held(vec![named("t-1", "Docs")], Some(vec![said]));
            let [row] = &of(&records, session, ReloadRequest::Known)[..] else { panic!("one server") };
            row.reload.as_ref().map(|reload| reload.offered)
        };
        let (claude, codex) = (chat(true, true), chat(true, false));

        assert_eq!(when_it_ends(ServerState::Connected, &claude), Some(Offered::Reload));
        assert_eq!(when_it_ends(ServerState::Failed, &claude), Some(Offered::ConnectNow));
        assert_eq!(when_it_ends(ServerState::Connected, &codex), None);
        assert_eq!(when_it_ends(ServerState::Failed, &codex), Some(Offered::ConnectNow));
    }

    #[test]
    fn the_agent_cant_reconnect_to_roundhouses_task_server() {
        for state in [ServerState::Connected, ServerState::Failed] {
            let records = held(Vec::new(), Some(vec![said(protocol::worker::TOOLS_SERVER, None, state)]));
            let rows = of(&records, &chat(true, true), ReloadRequest::Known);
            assert_eq!(rows[0].reload, None);
        }
    }

    #[test]
    fn a_card_says_whether_it_offers_anything_and_all_of_it_in_words() {
        let of = |session| ChatToolServers::of(&one_of_each(), session, None, ReloadRequest::Known).unwrap();
        let only = |servers| {
            let records = held(Vec::new(), Some(servers));
            ChatToolServers::of(&records, &chat(true, false), None, ReloadRequest::Known).unwrap()
        };

        assert!(of(&chat(false, false)).offers(), "one to sign in to");
        assert!(!only(vec![said("docs", None, ServerState::Connected)]).offers());
        let failed = only(vec![
            said("docs", None, ServerState::Connected),
            ToolServerState { error: Some("Refused".into()), ..said("search", None, ServerState::Failed) },
        ]);
        assert!(failed.offers());
        assert_eq!(failed.each_said(), "docs, Connected. search, Couldn’t connect, Refused.");
    }
}
