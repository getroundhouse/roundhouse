use std::sync::Arc;

use protocol::client::tool_sign_ins::ToolSignInTo;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ToolScopes;
use protocol::worker::{AskForToolAccess, AskReply, RenewToolServer, TokenNumber, WorkerAsk};
use tool_sign_in::{Script, StandIn};

use super::support::{WORKS, access, finished, start, told};
use crate::hub::Hub;
use crate::hub::tests::hub_in;
use crate::worker_link::WorkerLink;

/// The worker of `w`, a workspace of the project `r`, asks.
async fn asked(hub: &Arc<Hub>, ask: WorkerAsk) -> Result<AskReply, ApiError> {
    hub.answer_ask(&"w".into(), &WorkerLink::unconnected(), "s".into(), ask).await
}

/// Signs in to the new server `id` of `project`.
async fn signed_in(hub: &Hub, stand_in: &StandIn, id: &str, project: &str) {
    let url = stand_in.server().as_str().to_string();
    let to = ToolSignInTo::NewInProject { id: id.into(), name: "Linear".into(), url, project: project.into() };
    finished(hub, stand_in, start(&format!("sign-in-{id}"), to)).await.unwrap();
}

/// As of a server the hub hasn't, so a worker learns nothing of another project's, has no token of it renewed and
/// changes nothing of its sign-in.
#[tokio::test]
async fn a_worker_that_asks_of_a_server_its_project_hasnt_is_answered_as_of_none() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, stand_in) = (hub_in(dir.path()), StandIn::with(Script::default()).await);
    hub.store.add_project(&"r2".into(), &"repo-r2".into(), "second", "/second", 0).unwrap();
    signed_in(&hub, &stand_in, "t", "r2").await;
    let before = access(dir.path());
    let renew = || WorkerAsk::RenewToolServer(RenewToolServer { server: "t".into(), refused: TokenNumber::FIRST });
    let wants = ToolScopes::of(["admin"]);
    let more = WorkerAsk::AskForToolAccess(AskForToolAccess { server: "t".into(), refused: TokenNumber::FIRST, wants });
    let mut feed = hub.subscribe_feed();

    let renewed = asked(&hub, renew()).await;
    let wanted = asked(&hub, more).await;

    assert_eq!([renewed, wanted].map(|answer| answer.unwrap_err().code), [ErrorCode::NotFound; 2]);
    assert_eq!(access(dir.path()), before);
    assert_eq!(stand_in.asked_for("POST /token").len(), 1, "the sign-in's code, and no renewal");
    assert_eq!(told(&mut feed), [], "its record still says its sign-in works");
    assert_eq!(hub.store.list_records().unwrap().tool_servers[0].auth, WORKS);

    signed_in(&hub, &stand_in, "u", "r").await;
    let of_its_project =
        WorkerAsk::RenewToolServer(RenewToolServer { server: "u".into(), refused: TokenNumber::FIRST });
    let AskReply::ToolServer(theirs) = asked(&hub, of_its_project).await.unwrap() else { panic!("no server") };
    assert_eq!(theirs.id, "u".into());
}
