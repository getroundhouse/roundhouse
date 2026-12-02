use protocol::capability::Claimed;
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
    /// Beside how the server stands, until it's pointed at, since it works.
    Quietly,
    /// In the place of how it stands, which then goes under it, since it doesn't.
    Plainly,
    /// Beside how the server stands, at all times, since the agent doesn't have it yet.
    Always,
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
        let claims = &run.claims.setup;
        let connecting = |claim: Option<Claimed>, offered| {
            let server = server.filter(|_| request == ReloadRequest::Known)?;
            claim.map(|_| Self { by: ReloadBy::Connecting(server.clone()), offered })
        };
        match stands {
            Stands::Tools(_) | Stands::Connected => connecting(claims.tool_server_reload, Offered::Quietly),
            Stands::WhenItsTurnEnds { connected: true } => connecting(claims.tool_server_reload, Offered::Plainly),
            Stands::WhenItsTurnEnds { connected: false } | Stands::CantBeReached { .. } | Stands::SignInFromItsCli => {
                connecting(claims.tool_server_reconnect, Offered::Plainly)
            }
            // Whenever the hub would give it the server by itself, since a restart gives it every one.
            Stands::NotConnected => Some(Self { by: ReloadBy::Restarting(run.run), offered: Offered::Always }),
            Stands::NotSaid | Stands::Starting | Stands::NeedsSignIn { .. } | Stands::TurnedOff | Stands::Removed => {
                None
            }
        }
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
        let quietly = |name: &str| (name.to_string(), Offered::Quietly);
        let plainly = |name: &str| (name.to_string(), Offered::Plainly);
        let restarting = ("restarting run 1".to_string(), Offered::Always);

        let known = |session: &Session| offering(session, ReloadRequest::Known);

        let claude = known(&chat(true, true));
        assert_eq!(
            claude,
            [
                plainly("as-t-4"),
                quietly("as-t-2"),
                quietly("as-t-1"),
                plainly("as-t-3"),
                restarting.clone(),
                quietly("own connected"),
                plainly("own failed"),
                plainly("own sign in"),
            ],
            "by the names the agent has them under, in the order they're listed"
        );
        let codex = known(&chat(true, false));
        assert_eq!(codex, claude.into_iter().filter(|(_, how)| *how != Offered::Quietly).collect::<Vec<_>>());
        let only_restarting = [restarting];
        assert_eq!(known(&chat(false, false)), only_restarting, "a run of an older build, or an agent that can't");
        let none_said = Session { agent_capabilities: None, ..chat(true, true) };
        assert_eq!(known(&none_said), [], "whatever its kind can do");
        let unknown = offering(&chat(true, true), ReloadRequest::UnknownToTheHub);
        assert_eq!(unknown, only_restarting, "whatever the run claims, but for a restart, which is another request");
    }

    #[test]
    fn one_the_agent_is_to_connect_to_once_its_turn_ends_is_offered_plainly_as_the_run_claims() {
        let when_it_ends = |state, session: &Session| {
            let when = Some(ConnectsAgain::WhenItsTurnEnds);
            let said = ToolServerState { connects_again: when, ..said("as-t-1", Some("t-1"), state) };
            let records = held(vec![named("t-1", "Docs")], Some(vec![said]));
            let [row] = &of(&records, session, ReloadRequest::Known)[..] else { panic!("one server") };
            row.reload.as_ref().map(|reload| reload.offered)
        };
        let (claude, codex) = (chat(true, true), chat(true, false));

        assert_eq!(when_it_ends(ServerState::Connected, &claude), Some(Offered::Plainly));
        assert_eq!(when_it_ends(ServerState::Failed, &claude), Some(Offered::Plainly));
        assert_eq!(when_it_ends(ServerState::Connected, &codex), None);
        assert_eq!(when_it_ends(ServerState::Failed, &codex), Some(Offered::Plainly));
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
        assert_eq!(failed.each_said(), "docs, Connected. search, Can't be reached, Refused.");
    }
}
