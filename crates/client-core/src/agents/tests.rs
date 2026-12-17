// Against a stand-in hub on a Unix socket.
#![cfg(unix)]

use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, ReplyOutcome, admin};
use protocol::model::LoginDescription;

use super::*;
use crate::stand_in_hub::{self, Does};

fn described(kind: AgentKind) -> AgentDescription {
    AgentDescription {
        sign_in: None,
        kind,
        name: "Agent".to_string(),
        usage_heading: "Agent usage".to_string(),
        ..protocol::fixtures::claude()
    }
}

fn read_from(answer: ReplyOutcome) -> Result<Agents> {
    let dir = tempfile::tempdir().unwrap();
    let mut answer = Some(answer);
    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), move |request| {
        if request != ClientRequest::AgentList {
            return Does::Nothing;
        }
        answer.take().map_or(Does::HangsUp, |answer| Does::Answers(Box::new(answer)))
    });
    Agents::read(&client)
}

#[test]
fn a_new_chat_runs_the_first_kind_the_hub_describes_that_this_build_can_name() {
    let newer = described(AgentKind::Unknown);
    let listed = ClientResponse::Agents(admin::Agents { agents: vec![newer, described(AgentKind::Claude)] });

    let agents = read_from(ReplyOutcome::Response(listed)).unwrap();

    assert_eq!(agents.for_new_chat(), AgentKind::Claude);
    assert_eq!(agents.new_chat(), Some(&described(AgentKind::Claude)));
    assert_eq!(agents.of(AgentKind::Claude), Some(&described(AgentKind::Claude)));
    assert_eq!(agents.of(AgentKind::Unknown), None, "a chat of a kind from a newer hub has no description here");
}

#[test]
fn a_refusal_leaves_an_empty_list_but_losing_access_or_the_connection_fails_the_read() {
    let refused = ReplyOutcome::Error(ApiError::new(ErrorCode::Internal, "something else"));
    let agents = read_from(refused).unwrap();
    assert_eq!(agents, Agents::default());
    assert_eq!((agents.new_chat(), agents.for_new_chat()), (None, AgentKind::Claude), "a new chat runs Claude");

    let dir = tempfile::tempdir().unwrap();
    let denied = ReplyOutcome::Error(ApiError::new(ErrorCode::Unauthorized, "revoked"));
    assert!(read_from(denied).unwrap_err().is_unauthorized());

    let client = stand_in_hub::connect(&dir.path().join("hub.sock"), |_| Does::HangsUp);

    assert!(Agents::read(&client).is_err());
}

#[test]
fn a_kind_has_a_login_the_hub_can_be_given_when_its_description_says_what_makes_one() {
    let login = Some(LoginDescription { made_with: "claude setup-token".to_string(), lasts_ms: None });
    let claude = AgentDescription { login: login.clone(), ..described(AgentKind::Claude) };
    let newer = AgentDescription { login, ..described(AgentKind::Unknown) };

    let codex = AgentDescription {
        sign_in: Some(protocol::model::AgentSignIn::ChatGpt),
        login: None,
        ..described(AgentKind::Codex)
    };
    let unknown = AgentDescription {
        sign_in: Some(protocol::model::AgentSignIn::Unknown),
        login: None,
        ..described(AgentKind::Antigravity)
    };
    let agents =
        Agents { described: vec![newer, described(AgentKind::Claude), claude.clone(), codex.clone(), unknown] };

    assert_eq!(agents.with_logins().collect::<Vec<_>>(), [&claude, &codex], "only sign-ins the client knows");
    assert_eq!(agents.named().count(), 4);
}

#[test]
fn a_person_picks_an_agent_only_once_the_hub_names_two_this_build_can() {
    let newer = described(AgentKind::Unknown);
    let one = Agents { described: vec![newer.clone(), described(AgentKind::Claude)] };
    let two = Agents { described: vec![newer, described(AgentKind::Claude), described(AgentKind::Codex)] };

    assert!(one.to_choose_from().is_empty(), "a newer kind is no choice");
    let offered: Vec<_> = two.to_choose_from().into_iter().map(|agent| agent.kind).collect();
    assert_eq!(offered, [AgentKind::Claude, AgentKind::Codex], "in the order the hub lists them");
}
