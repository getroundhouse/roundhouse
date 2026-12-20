#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use protocol::client::listed::Listed;
use protocol::client::new_workspace::NewWorkspaceMade;
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubFrame, ReplyOutcome, admin};
use protocol::model::{AgentDescription, AgentKind, NewWorkspaceDraftToKeep, Rev, Session, Title, Workspace};

use super::*;
use crate::Connection;
use crate::stand_in_hub::{self, Does};

const TIMEOUT: Duration = Duration::from_secs(10);

fn claude() -> AgentDescription {
    protocol::fixtures::claude()
}

/// One workspace, listed at revision 1. Asked for its agents, it answers with `agents`, and any other request `answers`
/// has an answer for, with that.
fn stand_in(
    socket: &Path,
    agents: ReplyOutcome,
    mut answers: impl FnMut(&ClientRequest) -> Option<ReplyOutcome> + Send + 'static,
) -> Connection {
    stand_in_hub::connect(socket, move |request| {
        let answer = if let ClientRequest::Subscribe(subscribe) = &request {
            return stand_in_hub::subscribed(subscribe, |subscription_id, _| {
                let workspaces = vec![protocol::fixtures::workspace("w")];
                let records = Records { workspaces, rev: Rev::new(1), ..Records::default() };
                vec![HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::new(records)) }]
            });
        } else if request == ClientRequest::AgentList {
            agents.clone()
        } else if let Some(answer) = answers(&request) {
            answer
        } else {
            return Does::Nothing;
        };
        Does::Answers(Box::new(answer))
    })
}

fn following_on(
    socket: &Path,
    agents: ReplyOutcome,
    answers: impl FnMut(&ClientRequest) -> Option<ReplyOutcome> + Send + 'static,
) -> (Connection, RecordsFeed) {
    let client = stand_in(socket, agents, answers);
    let feed = RecordsFeed::start(&client);
    waiting::thread::until(TIMEOUT, "the copy never caught up", || feed.connected());
    (client, feed)
}

fn following(dir: &Path, agents: ReplyOutcome) -> RecordsFeed {
    following_on(&dir.join("hub.sock"), agents, |_| None).1
}

fn no_agents() -> ReplyOutcome {
    ReplyOutcome::Response(ClientResponse::Agents(admin::Agents { agents: Vec::new() }))
}

fn renamed() -> Workspace {
    Workspace { title: Some(Title::typed("Renamed").unwrap()), rev: Rev::new(2), ..protocol::fixtures::workspace("w") }
}

#[test]
fn retired_update_records_leave_startup_and_later_notices_usable() {
    use protocol::client::HubNotice;
    use serde_json::json;

    let (client, _) = stand_in_hub::pipe(|request| {
        let ClientRequest::Subscribe(subscribe) = request else {
            assert_eq!(request, ClientRequest::AgentList);
            return Does::Answers(Box::new(no_agents()));
        };
        stand_in_hub::subscribed(&subscribe, |subscription_id, _| {
            let decode = |frame: serde_json::Value| {
                protocol::frame::decode::<HubFrame>(&serde_json::to_vec(&frame).unwrap()).unwrap()
            };
            let offer =
                json!({"kind":"release_offered","offered":{"freshness":"current","value":{"version":"0.1.9"}},"rev":1});
            let listed = decode(json!({"frame":"listed","subscription_id":subscription_id,"listed":{
                "level":"hub","repos":[],"workspaces":[protocol::fixtures::workspace("w")],"sessions":[],"comments":[],
                "observations":[offer],"hub_update":{"looked_at_ms":1,"problem":null,"rev":1},"rev":1
            }}));
            let notice = |value| decode(json!({"frame":"notice","subscription_id":subscription_id,"notice":value}));
            vec![
                listed,
                notice(
                    json!({"notice":"hub_update","looked_at_ms":2,"problem":null,"attempt":{"state":"under_way","to":"0.1.9"},"rev":2}),
                ),
                notice(
                    json!({"notice":"observation","kind":"release_offered","offered":{"freshness":"current","value":{}},"rev":3}),
                ),
                notice(json!({"notice":"observation_removed","observation":{"kind":"release_offered"},"rev":4})),
                notice(json!({"notice":"removed","record":{"kind":"hub_update"},"rev":5})),
                HubFrame::Notice {
                    subscription_id,
                    notice: HubNotice::Workspace(Workspace {
                        rev: Rev::new(6),
                        ..protocol::fixtures::workspace("other")
                    }),
                },
            ]
        })
    });

    let feed = RecordsFeed::start(&client);
    waiting::thread::until(TIMEOUT, "the workspace after the retired notices", || {
        feed.snapshot().workspace(&"other".into()).is_some()
    });
    assert!(feed.snapshot().workspace(&"w".into()).is_some());
    assert!(feed.connected());
    assert!(client.agent_list().unwrap().is_empty());
}

#[test]
fn the_copy_holds_what_the_hubs_agents_offer_beside_its_records() {
    let dir = tempfile::tempdir().unwrap();

    let feed =
        following(dir.path(), ReplyOutcome::Response(ClientResponse::Agents(admin::Agents { agents: vec![claude()] })));

    let shown = feed.snapshot();
    assert_eq!(shown.agents().of(AgentKind::Claude), Some(&claude()));
    assert_eq!(shown.workspaces().len(), 1);
}

#[test]
fn a_hub_that_refuses_to_describe_its_agents_still_has_its_records_followed() {
    let dir = tempfile::tempdir().unwrap();
    let refused = ReplyOutcome::Error(ApiError::new(ErrorCode::Unsupported, "refused"));

    let feed = following(dir.path(), refused);

    let shown = feed.snapshot();
    assert_eq!(*shown.agents(), Agents::default());
    assert_eq!(shown.workspaces().len(), 1);
}

/// The stand-in tells of no change, so only the replies can bring them.
#[test]
fn the_copy_has_the_records_a_reply_carries_by_the_time_the_call_returns() {
    let dir = tempfile::tempdir().unwrap();
    let made = NewWorkspaceMade {
        workspace: Workspace { rev: Rev::new(3), ..protocol::fixtures::workspace("made") },
        session: Session { workspace_id: "made".into(), rev: Rev::new(3), ..protocol::fixtures::session("s") },
        unchosen: None,
        unsent: None,
    };
    let answer = made.clone();
    let (client, feed) = following_on(&dir.path().join("hub.sock"), no_agents(), move |request| {
        let made = answer.clone();
        let answer = if matches!(request, ClientRequest::WorkspaceRegenerateTitle(_)) {
            ClientResponse::Workspace(renamed())
        } else if matches!(request, ClientRequest::NewWorkspaceCreate(_)) {
            ClientResponse::NewWorkspaceMade(Box::new(made))
        } else {
            return None;
        };
        Some(ReplyOutcome::Response(answer))
    });
    while feed.changed().try_recv().is_ok() {}

    client.workspace_regenerate_title(&"w".into()).unwrap();
    client.new_workspace_create(&NewWorkspaceDraftToKeep::default(), crate::new_request_id()).unwrap();

    let shown = feed.snapshot();
    assert_eq!(shown.workspace(&"w".into()), Some(&renamed()));
    assert_eq!(shown.workspace(&"made".into()), Some(&made.workspace));
    assert_eq!(shown.session(&"s".into()), Some(&made.session));
    assert!(feed.changed().try_recv().is_ok(), "readers are told");
}

#[test]
fn a_copy_carried_on_on_a_new_connection_takes_in_what_its_replies_carry() {
    let dir = tempfile::tempdir().unwrap();
    let (_, feed) = following_on(&dir.path().join("first.sock"), no_agents(), |_| None);
    let next = stand_in(&dir.path().join("next.sock"), no_agents(), |request| {
        let regenerating = matches!(request, ClientRequest::WorkspaceRegenerateTitle(_));
        regenerating.then(|| ReplyOutcome::Response(ClientResponse::Workspace(renamed())))
    });
    feed.reconnect(&next);
    waiting::thread::until(TIMEOUT, "the copy never caught up again", || feed.connected());

    next.workspace_regenerate_title(&"w".into()).unwrap();

    assert_eq!(feed.snapshot().workspace(&"w".into()), Some(&renamed()));
}

#[test]
fn a_late_notice_list_or_reply_cannot_change_the_copy_on_another_connection() {
    use protocol::client::HubNotice;

    use crate::{ClientError, SubscriptionItem};

    let dir = tempfile::tempdir().unwrap();
    let answer = |_: &ClientRequest| Some(ReplyOutcome::Response(ClientResponse::Workspace(renamed())));
    let (old, feed) = following_on(&dir.path().join("old.sock"), no_agents(), answer);
    let next = stand_in(&dir.path().join("next.sock"), no_agents(), answer);

    feed.reconnect(&next);
    waiting::thread::until(TIMEOUT, "no replacement list", || feed.connected());
    let records = Records { workspaces: vec![renamed()], rev: Rev::new(10), ..Records::default() };
    for item in [
        SubscriptionItem::Notice(Box::new(HubNotice::Workspace(renamed()))),
        SubscriptionItem::Listed(Box::new(Listed::Hub(Box::new(records)))),
    ] {
        let result = feed.follow.quietly(|held| subscription::receive(&old, held, item));
        assert!(matches!(result, Err(ClientError::Disconnected)));
    }
    old.workspace_regenerate_title(&"w".into()).unwrap();

    assert_eq!(feed.snapshot().workspace(&"w".into()), Some(&protocol::fixtures::workspace("w")));
}
