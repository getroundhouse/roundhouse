use rrpc::Kind;
use serde_json::json;

use super::*;
use crate::capability::approvals::Asks;
use crate::client::v7::{ClientToHub, ClientV7, HubToClient};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::ClientDevice;

fn round_trip<T: rrpc::Message + Clone + PartialEq + std::fmt::Debug>(value: &T) {
    assert_eq!(&rrpc::decode::<T>(&rrpc::encode(value.clone()).unwrap()).unwrap(), value);
}

#[test]
fn the_hub_calls_back_over_the_clients_connection() {
    let hub = HubToClient::spec();
    assert_eq!(hub.caller, Some(rrpc::Side::Responder));
    assert_eq!(hub.profile, ClientToHub::spec().profile);
    assert_eq!(rrpc::protocol_id::<ClientV7>(), "roundhouse/client/7/rrpc/2");
    for (name, kind, timeout, ordered) in [
        ("CommandExecutor.resolve_folder", Kind::Query, RPC_TIMEOUT, false),
        ("CommandExecutor.start", Kind::Command, RPC_TIMEOUT, false),
    ] {
        let method = hub.method(name).unwrap();
        assert_eq!((method.kind, method.timeout, method.ordered), (kind, Some(timeout), ordered), "{name}");
    }
    assert_eq!(hub.method("Jobs.status").unwrap().kind, Kind::State);
}

#[test]
fn a_client_offers_answers_and_revokes_with_short_commands() {
    let spec = ClientToHub::spec();
    for (name, ordered) in
        [("ComputerAccess.advertise", true), ("ComputerAccess.decide", false), ("ComputerAccess.revoke", false)]
    {
        let method = spec.method(name).unwrap();
        assert_eq!((method.kind, method.timeout, method.ordered), (Kind::Command, Some(RPC_TIMEOUT), ordered));
    }
    assert_eq!(spec.method("ComputerAccess.permissions").unwrap().kind, Kind::State);
    assert_eq!(spec.method("CommandExecutor.start").unwrap_err(), rrpc::Error::Unsupported);
}

#[test]
fn debug_output_omits_what_a_command_printed() {
    let result = CommandResult {
        end: End::Exit(0),
        stdout: Output::new(b"made-up-secret".to_vec()),
        stderr: Output::new(Vec::new()),
        truncated: false,
    };
    round_trip(&result);
    assert!(!format!("{result:?}").contains("secret"));
}

#[test]
fn a_newer_refusal_reads_as_unknown_on_both_links() {
    #[rrpc::message]
    enum Newer {
        #[n(90)]
        Later,
    }
    assert_eq!(rrpc::decode::<Refusal>(&rrpc::encode(Newer::Later).unwrap()), Ok(Refusal::Unknown));
    assert_eq!(serde_json::from_str::<Refusal>(r#""later""#).unwrap(), Refusal::Unknown);
}

#[test]
fn only_historical_requests_name_a_prompt_source() {
    // An older client with no computer variant falls back to the unknown request.
    #[derive(serde::Deserialize)]
    #[serde(tag = "asks", rename_all = "snake_case")]
    enum Earlier {
        Call {},
        #[serde(other)]
        Unknown,
    }

    let device = |id: &str, name: &str| ClientDevice { id: id.into(), name: name.into() };
    let request = ComputerRequest {
        asked: Asked::Run { on: device("a", "Mac mini"), command: "ls".into(), cwd: "/Users/ada".into() },
        hub: "Mac Studio".into(),
        prompt_from: Some(device("b", "MacBook Pro")),
    };
    let asks = Asks::Computer { request: request.clone() };

    let line = serde_json::to_value(&asks).unwrap();

    assert_eq!(
        line,
        json!({
            "asks": "computer",
            "request": {
                "asked": {
                    "computer": "run",
                    "on": { "id": "a", "name": "Mac mini" },
                    "command": "ls",
                    "cwd": "/Users/ada",
                },
                "hub": "Mac Studio",
                "prompt_from": { "id": "b", "name": "MacBook Pro" },
            },
        })
    );
    assert_eq!(serde_json::from_value::<Asks>(line.clone()).unwrap(), asks);

    assert!(matches!(serde_json::from_value::<Earlier>(line), Ok(Earlier::Unknown)));

    let current = Asks::Computer { request: ComputerRequest { prompt_from: None, ..request } };
    let line = serde_json::to_value(&current).unwrap();
    assert!(line["request"].get("prompt_from").is_none());
    assert_eq!(serde_json::from_value::<Asks>(line).unwrap(), current);
}

/// The hub writes it for the agent, and a chat reads it back to draw the step.
#[test]
fn what_an_agent_is_told_of_a_command_reads_back_and_leaves_out_what_there_is_none_of() {
    let line = json!({
        "command_id": "c",
        "computer": { "id": "a", "name": "Mac mini" },
        "command": "ls",
        "state": "running",
        "message": "It's still running.",
    });

    let told: CommandTold = serde_json::from_value(line.clone()).unwrap();

    assert_eq!((told.state, told.exit_code, told.truncated), (ToldState::Running, None, false));
    assert_eq!(serde_json::to_value(told).unwrap(), line);
    assert_eq!(serde_json::from_value::<ToldState>(json!("paused")).unwrap(), ToldState::Unknown);
}

#[test]
fn an_answer_fits_only_what_it_was_asked_about() {
    let on = ClientDevice { id: "a".into(), name: "Mac mini".into() };
    let run = Asked::Run { on, command: "ls".into(), cwd: "/Users/ada".into() };
    for answer in [Answer::RunOnce, Answer::CommandsForChat, Answer::Deny] {
        assert!(answer.fits(&run));
        assert_eq!(answer.fits(&Asked::Unknown), answer == Answer::Deny);
    }
}

#[test]
fn permission_to_run_commands_is_for_one_chat_and_computer() {
    let grant = Grant { id: "id".into(), chat: "chat".into(), device: "a".into(), computer: "Mac mini".into() };
    let permissions = Permissions { through: 1, grants: vec![grant.clone()] };
    round_trip(&permissions);
    assert_eq!(permissions.commands_in(&grant.chat, &grant.device), Some(&grant));
    assert_eq!(permissions.commands_in(&grant.chat, &"b".into()), None);
    assert_eq!(permissions.commands_in(&"other".into(), &grant.device), None);
}
