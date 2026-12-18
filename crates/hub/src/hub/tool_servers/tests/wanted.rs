use std::sync::Arc;

use protocol::client::mcp_oauth::{Review, Target};
use protocol::client::tool_server_saves::SaveWhen;
use protocol::client::tool_servers::ToolServerAdd;
use protocol::client::tool_sign_ins::ToolSignInTo;
use protocol::model::{ToolScopes, ToolServerAuth, ToolServerAuthGiven, ToolServerKey, ToolSignInStatus};
use protocol::worker::{AskForToolAccess, AskReply, TokenNumber, ToolAccess, WorkerAsk};
use tool_sign_in::{Script, StandIn};

use super::support::{WORKS, finished, in_project, page, save, servers, signed_in, start, told, visited};
use crate::hub::Hub;
use crate::hub::tests::hub_in;
use crate::worker_link::WorkerLink;

const NEEDS_MORE_ACCESS: ToolServerAuth = ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsMoreAccess };

async fn selected(hub: &Hub, target: &Target) -> Vec<String> {
    let Review::Settings(review) = hub.oauth_inspect(target.clone()).await.unwrap() else { panic!() };
    review.selected
}

#[tokio::test]
async fn only_a_reconnect_to_the_same_server_and_issuer_keeps_a_narrower_selection() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let script = Script { challenge_scope: Some("read"), server_scopes: Some(vec!["write"]), ..Script::default() };
    let service = StandIn::with(script.clone()).await;
    let mut target = Target {
        project: "r".into(),
        server: "t".into(),
        name: "Reports".into(),
        url: service.server().to_string(),
        existing: None,
    };
    assert_eq!(selected(&hub, &target).await, ["read", "write"]);

    let auth = ToolServerAuthGiven::Key { header: "Authorization".into(), key: ToolServerKey::new("made-up-key") };
    let add = ToolServerAdd { id: target.server.clone(), name: target.name.clone(), url: target.url.clone(), auth };
    let saving = save(&hub, "add", in_project(add), SaveWhen::Anyway).unwrap();
    saving.saved.await.unwrap().unwrap();
    target.existing = Some(servers(&hub)[0].rev);
    assert_eq!(selected(&hub, &target).await, ["read", "write"], "switching from a key");

    let to = ToolSignInTo::Edit { id: target.server.clone(), name: None, url: None };
    let signed = finished(&hub, &service, start("sign-in", to)).await.unwrap();
    target.existing = Some(signed.rev);
    assert_eq!(selected(&hub, &target).await, ["read"], "the previous request when the grant was omitted");

    service.change(|s| s.issuer_path = "/another");
    assert_eq!(selected(&hub, &target).await, ["read", "write"], "new issuer");
    let other = StandIn::with(script).await;
    target.url = other.server().to_string();
    assert_eq!(selected(&hub, &target).await, ["read", "write"], "new server");
}

async fn asked(hub: &Arc<Hub>, refused: TokenNumber) -> ToolAccess {
    let wants = ToolScopes::of(["admin", "write"]);
    let ask = WorkerAsk::AskForToolAccess(AskForToolAccess { server: "t".into(), refused, wants });
    let answer = hub.answer_ask(&"w".into(), &WorkerLink::unconnected(), "s".into(), ask).await.unwrap();
    let AskReply::ToolAccess(access) = answer else { panic!("{answer:?}") };
    access
}

#[tokio::test]
async fn every_client_is_told_once_that_a_server_wants_more_access_and_signing_in_again_asks_for_all_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, stand_in) = (hub_in(dir.path()), StandIn::with(Script::default()).await);
    signed_in(&hub, &stand_in).await;
    let mut feed = hub.subscribe_feed();

    let answered = (asked(&hub, TokenNumber::FIRST).await, asked(&hub, TokenNumber::FIRST).await);
    let told: Vec<_> = told(&mut feed).into_iter().map(|server| server.auth).collect();
    let page = page(&hub, start("again", ToolSignInTo::Again { id: "t".into() })).await;
    let again = hub.tool_sign_in_finish(visited("again", &stand_in, &page)).await.unwrap();

    assert_eq!(answered, (ToolAccess::SignInAgain, ToolAccess::SignInAgain));
    assert_eq!(told, [NEEDS_MORE_ACCESS]);
    assert!(page.as_str().contains("&scope=read+write+admin"), "{}", page.as_str());
    assert_eq!((&again.auth, servers(&hub)), (&WORKS, vec![again.clone()]));
}
