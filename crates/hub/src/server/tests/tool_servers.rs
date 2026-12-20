//! What's kept, in what order, and what's refused is tested in `crate::tool_servers`, and what a save does, in
//! `crate::hub`.

use std::path::Path;
use std::sync::Arc;

use protocol::client::listed::Listed;
use protocol::client::project_tool_servers::ProjectToolServerAdd;
use protocol::client::subscriptions::{Subject, Subscribe, Subscription};
use protocol::client::tool_server_checks::{ToolServerCheck, ToolServerChecked, ToolServerToCheck};
use protocol::client::tool_server_saves::{SaveWhen, ToolServerSave, ToolServerSaveCancel, ToolServerSaved};
use protocol::client::tool_servers::{ToolServerAdd, ToolServerEdit, ToolServerRemove};
use protocol::client::tool_sign_ins::{
    REDIRECT_PORTS, ToolSignInBegun, ToolSignInCancel, ToolSignInFinish, ToolSignInReturned, ToolSignInStart,
    ToolSignInTo, redirect,
};
use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, ErrorCode, HubFrame, HubNotice, ReplyOutcome, Request,
};
use protocol::model::{RecordKey, ToolServer, ToolServerAuth, ToolServerAuthGiven, ToolServerKey, ToolSignInStatus};
use tool_sign_in::{Asks, AuthorizationPage, Gate, Script, StandIn};

use super::{Connection, WAIT};
use crate::hub::Hub;
use crate::hub::tests::{hub_in, hub_in_again, store_of};

async fn client(hub: &Arc<Hub>) -> Connection {
    Connection::greeted(hub, CLIENT_PROTOCOL_VERSION).await
}

async fn following(hub: &Arc<Hub>) -> (Connection, Vec<ToolServer>) {
    let mut client = client(hub).await;
    let start = vec![Subscription::new(1, Subject::Hub)];
    client.reply(1, &ClientRequest::Subscribe(Subscribe { stop: Vec::new(), start })).await;
    let list = |frame: &HubFrame| {
        let HubFrame::Listed { listed: Listed::Hub(records), .. } = frame else { return None };
        Some(records.tool_servers.clone())
    };
    client.until("its list", |sent| sent.iter().any(|frame| list(frame).is_some())).await;
    let listed = client.sent.iter().find_map(list).unwrap();
    (client, listed)
}

async fn told(client: &mut Connection, notice: &HubNotice) {
    let told = |frame: &HubFrame| matches!(frame, HubFrame::Notice { notice: told, .. } if told == notice);
    client.until("the notice", |sent| sent.iter().any(told)).await;
}

async fn ask(client: &mut Connection, id: u64, request: impl Request) -> ToolServer {
    let reply = client.reply(id, &request.into_request()).await;
    let ReplyOutcome::Response(ClientResponse::ToolServer(server)) = reply else { panic!("{reply:?}") };
    server
}

fn add(id: &str, name: &str, auth: ToolServerAuthGiven) -> ToolServerAdd {
    ToolServerAdd { id: id.into(), name: name.into(), url: "https://mcp.example.com/mcp".into(), auth }
}

fn in_project(add: ToolServerAdd) -> ToolServerToCheck {
    ToolServerToCheck::AddToProject(ProjectToolServerAdd { project: "r".into(), add })
}

async fn save_in_project(client: &mut Connection, id: u64, add: ToolServerAdd) -> ToolServer {
    let save = ToolServerSave { id: id.to_string().into(), of: in_project(add), when: SaveWhen::Anyway };
    let reply = client.reply(id, &save.into_request()).await;
    let ReplyOutcome::Response(ClientResponse::ToolServerSaved(ToolServerSaved::Saved { server })) = reply else {
        panic!("{reply:?}")
    };
    server
}

#[tokio::test]
async fn an_older_app_cannot_check_save_or_sign_in_to_a_global_server() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut client = client(&hub).await;
    let adding = || add("t", "Linear", a_key());
    let of = || ToolServerToCheck::Add(adding());
    let ToolServerAdd { id, name, url, .. } = adding();
    let to = ToolSignInTo::New { id, name, url };
    let requests = [
        adding().into_request(),
        ToolServerCheck { of: of() }.into_request(),
        ToolServerSave { id: "s".into(), of: of(), when: SaveWhen::Listed }.into_request(),
        ToolServerSave { id: "a".into(), of: of(), when: SaveWhen::Anyway }.into_request(),
        ToolSignInStart { id: "i".into(), to, redirect: redirect(REDIRECT_PORTS[0]) }.into_request(),
    ];
    for (id, request) in (2..).zip(requests) {
        let reply = client.reply(id, &request).await;
        assert!(
            matches!(&reply, ReplyOutcome::Error(e) if e.code == ErrorCode::Unsupported && e.message.contains("Update Roundhouse")),
            "{reply:?}"
        );
    }
    assert!(following(&hub).await.1.is_empty());
}

fn a_key() -> ToolServerAuthGiven {
    ToolServerAuthGiven::Key { header: "Authorization".into(), key: ToolServerKey::new("made-up") }
}

fn files_in(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("tool-servers")).unwrap().count()
}

#[tokio::test]
async fn a_server_one_client_adds_to_a_project_edits_and_removes_reaches_another() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut adds = client(&hub).await;
    let (mut second, listed) = following(&hub).await;

    let to_a_project = ProjectToolServerAdd { project: "r".into(), add: add("t", "Linear", a_key()) };
    let save =
        ToolServerSave { id: "s".into(), of: ToolServerToCheck::AddToProject(to_a_project), when: SaveWhen::Anyway };
    let reply = adds.reply(2, &save.into_request()).await;
    let ReplyOutcome::Response(ClientResponse::ToolServerSaved(ToolServerSaved::Saved { server: added })) = reply
    else {
        panic!("{reply:?}")
    };
    told(&mut second, &HubNotice::ToolServer(added.clone())).await;
    let listing = store_of(&hub).get_project(&"r".into()).unwrap();
    told(&mut second, &HubNotice::Project(listing.clone())).await;
    let rename =
        ToolServerEdit { id: "t".into(), name: Some("Sentry".into()), url: None, auth: None, saved_anyway: false };
    let edited = ask(&mut adds, 3, rename).await;
    told(&mut second, &HubNotice::ToolServer(edited.clone())).await;
    let removed = ask(&mut adds, 4, ToolServerRemove { id: "t".into() }).await;
    second
        .until("its removal", |sent| {
            let gone = RecordKey::ToolServer { id: "t".into() };
            sent.iter().any(|frame| {
                matches!(frame, HubFrame::Notice { notice: HubNotice::Removed { record, .. }, .. } if *record == gone)
            })
        })
        .await;

    assert_eq!(listed, []);
    assert_eq!(edited.name.as_str(), "Sentry");
    assert_eq!(listing.tool_servers, Some(["t".into()].into()));
    assert_eq!(removed, edited);
    let without = store_of(&hub).get_project(&"r".into()).unwrap();
    told(&mut second, &HubNotice::Project(without.clone())).await;
    assert_eq!(without.tool_servers, Some([].into()));
}

/// What's asked, and what's made of the answer, is tested in `crate::hub` and the `tool-sign-in` crate.
#[tokio::test]
async fn a_client_is_answered_with_what_a_check_comes_to_and_nothing_is_added() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script { asks: Asks::Nothing, ..Script::default() };
    let (hub, stand_in) = (hub_in(dir.path()), StandIn::with(script).await);
    let mut client = client(&hub).await;
    let url = stand_in.server().as_str().to_string();
    let of = in_project(ToolServerAdd { url, ..add("t", "Linear", a_key()) });

    let reply = client.reply(2, &ToolServerCheck { of }.into_request()).await;

    let ReplyOutcome::Response(ClientResponse::ToolServerChecked(checked)) = reply else { panic!("{reply:?}") };
    assert_eq!(checked, ToolServerChecked::Listed { tools: 2 });
    assert_eq!(following(&hub).await.1, []);
}

fn save(id: &str, stand_in: &StandIn) -> ClientRequest {
    let url = stand_in.server().as_str().to_string();
    let of = in_project(ToolServerAdd { url, ..add("t", "Linear", ToolServerAuthGiven::Neither) });
    ToolServerSave { id: id.into(), of, when: SaveWhen::Listed }.into_request()
}

async fn held(gate: &Gate) -> StandIn {
    StandIn::with(Script { asks: Asks::Nothing, server_after: Some(gate.clone()), ..Script::default() }).await
}

/// The save is under way as the connection reads it, before the next request, so the cancel finds it.
#[tokio::test]
async fn a_save_cancelled_straight_after_its_sent_is_let_go_of_and_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let (hub, held) = (hub_in(dir.path()), held(&gate).await);
    let mut client = client(&hub).await;

    client.write(2, &save("s", &held)).await;
    client.write(3, &ToolServerSaveCancel { id: "s".into() }.into_request()).await;
    let saved = client.reply_to(2).await;
    let cancelled = |frame: &HubFrame| {
        matches!(frame, HubFrame::Reply { id: 3, outcome: ReplyOutcome::Response(ClientResponse::Ok) })
    };
    client.until("the cancel's reply", |sent| sent.iter().any(cancelled)).await;

    assert!(
        matches!(saved, ReplyOutcome::Response(ClientResponse::ToolServerSaved(ToolServerSaved::Cancelled))),
        "{saved:?}"
    );
    assert_eq!(following(&hub).await.1, []);
}

/// A request carries on after its client has gone, so the app won't replace a hub that says it's working on one.
#[tokio::test]
async fn a_hub_reports_a_request_for_as_long_as_it_works_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let (hub, held) = (hub_in(dir.path()), held(&gate).await);
    let mut client = client(&hub).await;
    let before = hub.status().requests;

    client.write(2, &save("s", &held)).await;
    waiting::task::until(WAIT, "its server to be asked", || held.asked().len() == 1).await;
    let meanwhile = hub.status().requests;
    gate.open();
    client.reply_to(2).await;

    assert_eq!((before, meanwhile), (0, 1), "counted while it's worked on");
    assert_eq!(hub.status().requests, 0, "and not once it's answered");
}

/// Another save of its ID is refused while it's under way, so once one isn't, it has ended, though its server hasn't
/// answered.
#[tokio::test]
async fn a_save_whose_connection_closes_while_its_server_is_asked_is_let_go_of() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let (hub, held) = (hub_in(dir.path()), held(&gate).await);
    let mut goes = client(&hub).await;
    goes.write(2, &save("s", &held)).await;
    waiting::task::until(WAIT, "it wasn't asked", || held.asked().len() == 1).await;

    drop(goes);
    let unknown = ToolServerSave { id: "s".into(), of: ToolServerToCheck::Unknown, when: SaveWhen::Listed };
    let again = waiting::task::until_ok_async(WAIT, || {
        let (hub, unknown) = (hub.clone(), unknown.clone().into_request());
        async move {
            match client(&hub).await.reply(2, &unknown).await {
                ReplyOutcome::Error(e) if e.code == ErrorCode::Conflict => Err("the save is still under way"),
                other @ (ReplyOutcome::Response(_) | ReplyOutcome::Error(_)) => Ok(other),
            }
        }
    })
    .await;

    assert!(matches!(&again, ReplyOutcome::Error(e) if e.code == ErrorCode::InvalidRequest), "{again:?}");
    assert_eq!(following(&hub).await.1, []);
}

/// How it's waited for, finished and refused is tested in `crate::hub`.
#[tokio::test]
async fn a_server_one_client_signs_in_to_reaches_another_and_a_cancelled_sign_in_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, stand_in) = (hub_in(dir.path()), StandIn::with(Script::default()).await);
    let mut signs_in = client(&hub).await;
    let (mut second, _) = following(&hub).await;
    let start = |id: &str, server: &str| {
        let url = stand_in.server().as_str().to_string();
        let to = ToolSignInTo::NewInProject { project: "r".into(), id: server.into(), name: server.into(), url };
        ToolSignInStart { id: id.into(), to, redirect: redirect(REDIRECT_PORTS[0]) }
    };

    let begun = signs_in.reply(2, &start("i", "linear").into_request()).await;
    let ReplyOutcome::Response(ClientResponse::ToolSignInBegun(ToolSignInBegun::Page { page })) = begun else {
        panic!("{begun:?}")
    };
    let returned = ToolSignInReturned::new(stand_in.visit(&AuthorizationPage::new(page.as_str())));
    let server = ask(&mut signs_in, 3, ToolSignInFinish { id: "i".into(), returned: returned.clone() }).await;
    told(&mut second, &HubNotice::ToolServer(server.clone())).await;
    signs_in.reply(4, &start("cancelled", "docs").into_request()).await;
    let cancelled = signs_in.reply(5, &ToolSignInCancel { id: "cancelled".into() }.into_request()).await;
    let finished = signs_in.reply(6, &ToolSignInFinish { id: "cancelled".into(), returned }.into_request()).await;

    assert_eq!(server.auth, ToolServerAuth::SignIn { status: ToolSignInStatus::Works });
    assert!(matches!(cancelled, ReplyOutcome::Response(ClientResponse::Ok)), "{cancelled:?}");
    assert!(matches!(&finished, ReplyOutcome::Error(e) if e.code == ErrorCode::NotFound), "{finished:?}");
}

#[tokio::test]
async fn servers_are_there_after_the_hub_restarts_with_a_key_and_with_neither() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut adds = client(&hub).await;
    let key = save_in_project(&mut adds, 2, add("k", "Linear", a_key())).await;
    let neither = save_in_project(&mut adds, 3, add("n", "Docs", ToolServerAuthGiven::Neither)).await;
    drop((adds, hub));

    let again = hub_in_again(dir.path());
    // As a hub does as it starts.
    again.tidy_logins().await;
    let (_, listed) = following(&again).await;

    assert_eq!(listed, [neither, key]);
    assert_eq!(files_in(dir.path()), 1, "its key is there too");
}

/// What adding one left as the hub stopped, a file no server names, goes as the next hub starts.
#[tokio::test]
async fn a_server_removed_leaves_no_key_behind_and_neither_does_one_the_hub_stopped_adding() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let mut client = client(&hub).await;
    save_in_project(&mut client, 2, add("k", "Linear", a_key())).await;
    let kept = files_in(dir.path());

    ask(&mut client, 3, ToolServerRemove { id: "k".into() }).await;
    let left = files_in(dir.path());
    drop((client, hub));
    let stray = dir.path().join("tool-servers").join(crate::login_files::LoginFile::new().as_str());
    std::fs::write(stray, r#"{"format":"key","key":"made-up"}"#).unwrap();
    let again = hub_in_again(dir.path());
    again.tidy_logins().await;
    let (_, listed) = following(&again).await;

    assert_eq!((kept, left, files_in(dir.path())), (1, 0, 0));
    assert_eq!(listed, []);
}
