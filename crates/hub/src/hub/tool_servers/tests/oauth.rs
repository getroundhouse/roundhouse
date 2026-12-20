use protocol::client::ErrorCode;
use protocol::client::mcp_oauth::{
    Begin, Change, ClientSecret, Finish, Finished, Manage, OAuthErrorCode, Problem, Review, Saved, Selection, Started,
    Target, registered_redirect,
};
use protocol::model::{ToolServerAuth, ToolSignInStatus};
use tool_sign_in::{Gate, Person, Refreshing, Registers, Script, StandIn};

use super::support::{WORKS, servers, until_asked_for_tokens, visited};
use crate::hub::Hub;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::incoming::ClientAccess;

const CANT_RENEW: ToolServerAuth = ToolServerAuth::SignIn { status: ToolSignInStatus::CantRenew };

fn access(key: &str) -> ClientAccess {
    // A reviewed sign-in can outlive the connection that started it.
    ClientAccess::for_test(key).0
}

fn new(server: &StandIn) -> Begin {
    let target = Target {
        project: "r".into(),
        server: "tools".into(),
        name: "Tools".into(),
        url: server.server().as_str().into(),
        existing: None,
    };
    let client = Selection::New {
        client_id: server.register_client(registered_redirect()),
        name: "Office".into(),
        secret: Some(ClientSecret::new("first-secret")),
    };
    let scopes = vec!["read".into(), "write".into()];
    Begin { id: "first".into(), target, issuer: server.issuer(), client, scopes, redirect: registered_redirect() }
}

async fn server() -> StandIn {
    StandIn::with(Script {
        client_auth_methods: Some(vec!["client_secret_post"]),
        client_documents: false,
        ..Script::default()
    })
    .await
}

async fn approval(hub: &Hub, server: &StandIn, begin: Begin) -> Finish {
    let id = begin.id.clone();
    let (access, _connection) = ClientAccess::for_test("one");
    let Started::Page(page) = hub.oauth_begin(access, begin).await.unwrap() else { panic!() };
    Finish { id: id.clone(), returned: visited(id.as_str(), server, &page).returned }
}

async fn connected(hub: &Hub, server: &StandIn) -> Saved {
    let finish = approval(hub, server, new(server)).await;
    let (access, _connection) = ClientAccess::for_test("one");
    assert_eq!(hub.oauth_finish(&access, finish).await.unwrap(), Finished::SignedIn("tools".into()));
    hub.oauth_clients("r".into()).await.unwrap().pop().unwrap()
}

#[tokio::test]
async fn a_restart_and_renewal_use_the_replacement_secret_without_copying_it_into_the_grant() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let client = connected(&hub, &server).await;
    server.change(|s| s.refreshing = Refreshing::Refused("invalid_client"));
    hub.check_tool_sign_ins(hub.now_ms() + 3_500_000).await;
    hub.tool_sign_ins.renewing.ended().await;
    assert_eq!(servers(&hub)[0].auth, CANT_RENEW);
    server.change(|s| s.refreshing = Refreshing::Works);
    let change = Change::Replace { secret: ClientSecret::new("second-secret"), confirmed: client.servers.clone() };
    let request = Manage { project: "r".into(), registration: client.registration, revision: client.revision, change };
    let saved = hub.oauth_manage(access("one"), request).await.unwrap();
    drop(hub);

    let hub = hub_in_again(dir.path());
    assert_eq!(hub.oauth_clients("r".into()).await.unwrap(), saved);
    assert_eq!(servers(&hub)[0].auth, CANT_RENEW);
    hub.check_tool_sign_ins(hub.now_ms() + 3_500_000).await;
    hub.tool_sign_ins.renewing.ended().await;
    assert_eq!(servers(&hub)[0].auth, WORKS);
    let exchanges = server.asked_for("POST /token");
    assert_eq!(exchanges.len(), 3);
    assert_eq!(exchanges[1].form("client_secret").as_deref(), Some("first-secret"));
    assert_eq!(exchanges[1].form("grant_type").as_deref(), Some("refresh_token"));
    assert_eq!(exchanges[2].form("client_secret").as_deref(), Some("second-secret"));
    let files = std::fs::read_dir(dir.path().join("tool-servers"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 2);
    assert!(files.iter().all(|file| !file.contains("first-secret")));
    assert_eq!(files.iter().filter(|file| file.contains("second-secret")).count(), 1);
    assert!(files.iter().filter(|file| file.contains("refresh")).all(|file| !file.contains("second-secret")));
}

#[tokio::test]
async fn a_different_device_or_project_cannot_finish_or_use_a_registration() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let finish = approval(&hub, &server, new(&server)).await;
    hub.oauth_cancel(&access("two"), &finish.id);
    assert_eq!(
        hub.oauth_finish(&access("two"), finish.clone()).await.unwrap(),
        Finished::Failed(Problem::StartAgain, None)
    );
    assert_eq!(hub.tool_sign_in_finish(visited_as_legacy(&finish)).await.unwrap_err().code, ErrorCode::NotFound);
    assert!(server.asked_for("POST /token").is_empty());
    hub.oauth_finish(&access("one"), finish.clone()).await.unwrap();
    assert_eq!(hub.oauth_finish(&access("two"), finish).await.unwrap(), Finished::Failed(Problem::StartAgain, None));

    hub.store.add_project(&"r2".into(), &"repo-r2".into(), "second", "/second", 0).unwrap();
    let app = hub.oauth_clients("r".into()).await.unwrap().pop().unwrap();
    let mut request = new(&server);
    request.target.project = "r2".into();
    request.target.server = "other".into();
    request.id = "second".into();
    request.client = Selection::Saved { client_id: app.registration.client_id, revision: app.revision };
    let Review::Settings(review) = hub.oauth_inspect(request.target.clone()).await.unwrap() else { panic!() };
    assert!(review.clients.is_empty());
    assert_eq!(hub.oauth_begin(access("one"), request).await.unwrap_err().code, ErrorCode::Conflict);
}

fn visited_as_legacy(finish: &Finish) -> protocol::client::tool_sign_ins::ToolSignInFinish {
    protocol::client::tool_sign_ins::ToolSignInFinish { id: finish.id.clone(), returned: finish.returned.clone() }
}

#[tokio::test]
async fn changing_clients_waits_for_approval_and_keeps_the_old_one_unused() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let original = connected(&hub, &server).await;
    let mut request = new(&server);
    request.id = "denied".into();
    request.target.existing = Some(servers(&hub)[0].rev);
    let Review::Settings(review) = hub.oauth_inspect(request.target.clone()).await.unwrap() else { panic!() };
    assert_eq!(review.current.as_ref(), Some(&original.registration.client_id));
    assert_eq!(review.selected, ["read", "write"]);
    server.change(|s| s.person = Person::Refuses);
    let denied = approval(&hub, &server, request.clone()).await;
    assert_eq!(hub.oauth_finish(&access("one"), denied).await.unwrap(), Finished::Declined);
    assert_eq!(hub.oauth_clients("r".into()).await.unwrap(), std::slice::from_ref(&original));
    server.change(|s| s.person = Person::Approves);
    request.id = "approved".into();
    let yes = approval(&hub, &server, request).await;
    hub.oauth_finish(&access("one"), yes).await.unwrap();
    let list = hub.oauth_clients("r".into()).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].registration, original.registration);
    assert!(list[0].servers.is_empty());
    assert_eq!(list[1].servers, original.servers);
}

#[tokio::test]
async fn registration_refusal_offers_client_details_and_challenge_scopes_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = StandIn::with(Script {
        client_documents: false,
        registers: Registers::Says(400, serde_json::json!({"error":"invalid_client_metadata"})),
        ..Script::default()
    })
    .await;
    let mut request = new(&server);
    request.client = Selection::Automatic;
    assert_eq!(hub.oauth_begin(access("one"), request.clone()).await.unwrap(), Started::RegistrationRequired);
    request.scopes.pop();
    assert_eq!(hub.oauth_begin(access("one"), request).await.unwrap(), Started::Failed(Problem::ReviewPermissions));
    assert!(servers(&hub).is_empty());
}

#[tokio::test]
async fn unchecking_offline_access_keeps_it_out_of_the_browser_request() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    server.change(|s| {
        s.server_scopes = Some(vec!["read", "write", "offline_access"]);
        s.authorization_scopes = Some(vec!["offline_access"]);
    });
    let mut request = new(&server);
    let Review::Settings(review) = hub.oauth_inspect(request.target.clone()).await.unwrap() else { panic!() };
    assert_eq!(review.selected, ["read", "write", "offline_access"]);
    request.scopes = review.selected.iter().filter(|id| *id != "offline_access").cloned().collect();
    let Started::Page(page) = hub.oauth_begin(access("one"), request.clone()).await.unwrap() else { panic!() };
    assert!(!page.as_str().contains("offline_access"));
    hub.oauth_cancel(&access("one"), &request.id);
    request.scopes = review.selected;
    let Started::Page(page) = hub.oauth_begin(access("one"), request).await.unwrap() else { panic!() };
    assert!(page.as_str().contains("scope=read+write+offline_access&prompt=consent"));
}

#[tokio::test]
async fn an_older_client_is_refused_before_it_opens_the_browser_for_a_bound_server() {
    use protocol::client::tool_sign_ins::ToolSignInTo;

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let saved = connected(&hub, &server).await;
    let id = saved.servers[0].clone();
    server.change(|s| s.client_documents = true);
    let before = server.asked().len();
    for to in [ToolSignInTo::Again { id: id.clone() }, ToolSignInTo::Edit { id, name: None, url: None }] {
        let start = super::support::start("older", to);
        assert_eq!(hub.tool_sign_in_start(start).await.unwrap_err().code, ErrorCode::InvalidRequest);
    }
    assert_eq!(server.asked().len(), before);
}

fn edit(client: &Saved, change: Change) -> Manage {
    Manage { project: "r".into(), registration: client.registration.clone(), revision: client.revision, change }
}

#[tokio::test]
async fn a_second_server_must_use_the_saved_registration_and_be_in_the_rotation_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let client = connected(&hub, &server).await;
    let mut request = new(&server);
    request.target.server = "mail".into();
    request.target.name = "Mail".into();
    request.id = "mail".into();
    let client_id = client.registration.client_id.clone();
    request.client = Selection::New { client_id: client_id.clone(), name: "Duplicate".into(), secret: None };
    assert_eq!(hub.oauth_begin(access("one"), request.clone()).await.unwrap_err().code, ErrorCode::Conflict);
    request.client = Selection::Saved { client_id, revision: client.revision };
    request.issuer.push('/');
    assert_eq!(hub.oauth_begin(access("one"), request.clone()).await.unwrap(), Started::Failed(Problem::ReviewIssuer));
    request.issuer = server.issuer();
    let second = approval(&hub, &server, request).await;
    hub.oauth_finish(&access("one"), second).await.unwrap();
    for asked in server.asked_for("POST /token") {
        assert_eq!(asked.form("client_secret").as_deref(), Some("first-secret"));
    }
    let change = Change::Replace { secret: ClientSecret::new("replacement"), confirmed: client.servers.clone() };
    let latest = hub.oauth_clients("r".into()).await.unwrap().pop().unwrap();
    assert_eq!(latest.servers.len(), 2);
    for refused in [Change::Remove, change] {
        assert_eq!(
            hub.oauth_manage(access("one"), edit(&latest, refused)).await.unwrap_err().code,
            ErrorCode::Conflict
        );
    }
    let change = Change::Rename("Office mail".into());
    let saved = hub.oauth_manage(access("one"), edit(&latest, change)).await.unwrap();
    assert_eq!(saved[0].name, "Office mail");
    assert_ne!(saved[0].revision, latest.revision);
}

#[tokio::test]
async fn tidying_keeps_the_grant_when_a_shared_secret_is_missing_and_replacement_repairs_it() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let client = connected(&hub, &server).await;
    let file = hub.store.oauth_files().unwrap().pop().unwrap();
    let files = dir.path().join("tool-servers");
    std::fs::remove_file(files.join(file.as_str())).unwrap();
    hub.tool_servers.tidy().unwrap();
    assert_eq!(hub.oauth_clients("r".into()).await.unwrap(), std::slice::from_ref(&client));
    let mut request = new(&server);
    request.target.server = "mail".into();
    request.target.name = "Mail".into();
    request.client = Selection::Saved { client_id: client.registration.client_id.clone(), revision: client.revision };
    assert_eq!(hub.oauth_begin(access("one"), request).await.unwrap(), Started::Failed(Problem::MissingSecret));
    hub.check_tool_sign_ins(hub.now_ms() + 3_500_000).await;
    hub.tool_sign_ins.renewing.ended().await;
    assert_eq!(servers(&hub)[0].auth, CANT_RENEW);
    let change = Change::Replace { secret: ClientSecret::new("repaired"), confirmed: client.servers.clone() };
    let saved = hub.oauth_manage(access("one"), edit(&client, change)).await.unwrap();
    let replacement = hub.store.oauth_files().unwrap().pop().unwrap();
    let path = files.join(replacement.as_str());
    hub.tool_servers.remove(&client.servers[0]).unwrap();
    assert!(path.is_file());
    assert!(hub.oauth_manage(access("one"), edit(&saved[0], Change::Remove)).await.unwrap().is_empty());
    assert!(!path.exists());
}

#[tokio::test]
async fn deleting_a_project_removes_the_grant_and_its_client_secret() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let project = "r2".into();
    hub.store.add_project(&project, &"repo-r2".into(), "second", "/second", 0).unwrap();
    let mut request = new(&server);
    request.target.project = project.clone();
    let finish = approval(&hub, &server, request).await;
    hub.oauth_finish(&access("one"), finish).await.unwrap();
    let count = || std::fs::read_dir(dir.path().join("tool-servers")).unwrap().count();
    assert_eq!(count(), 2);
    let current = hub.store.get_project(&project).unwrap();
    let archived = hub.store.set_archived(&project, current.rev, true).unwrap();
    hub.tool_servers.delete_project(&project, archived.rev).unwrap();
    assert_eq!(count(), 0);
    assert!(hub.store.oauth_clients(&project).unwrap().is_empty());
}

#[tokio::test]
async fn a_rejection_for_an_old_secret_cannot_mark_the_replacement_as_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let client = connected(&hub, &server).await;
    let gate = Gate::closed();
    server.change(|s| {
        s.refreshing = Refreshing::Refused("bad_client_secret");
        s.answers_after = Some(gate.clone());
    });
    hub.check_tool_sign_ins(hub.now_ms() + 3_500_000).await;
    until_asked_for_tokens(&server, 2).await;
    let change = Change::Replace { secret: ClientSecret::new("next"), confirmed: client.servers.clone() };
    hub.oauth_manage(access("one"), edit(&client, change)).await.unwrap();
    gate.open();
    hub.tool_sign_ins.renewing.ended().await;
    assert_eq!(servers(&hub)[0].auth, WORKS);
}

#[tokio::test]
async fn only_the_server_whose_renewal_failed_changes_status_and_it_recovers_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let client = connected(&hub, &server).await;
    let mut request = new(&server);
    request.target.server = "mail".into();
    request.target.name = "Mail".into();
    request.id = "second".into();
    request.client = Selection::Saved { client_id: client.registration.client_id, revision: client.revision };
    let second = approval(&hub, &server, request).await;
    hub.oauth_finish(&access("one"), second).await.unwrap();

    for (answer, expected) in [
        (Refreshing::Answers(503), WORKS),
        (Refreshing::Refused("bad_client_secret"), CANT_RENEW),
        (Refreshing::Works, WORKS),
        (Refreshing::Refused("invalid_grant"), super::support::NEEDS_SIGN_IN),
    ] {
        server.change(|s| s.refreshing = answer);
        let due = hub.tool_servers.check_sign_ins(hub.now_ms() + 3_500_000).unwrap().due;
        let first = due.into_iter().find(|d| d.server.as_str() == "tools").unwrap();
        hub.renew_tool_sign_in(first);
        hub.tool_sign_ins.renewing.ended().await;
        let status = |id: &str| servers(&hub).into_iter().find(|s| s.id.as_str() == id).unwrap().auth;
        assert_eq!(status("tools"), expected);
        assert_eq!(status("mail"), WORKS);
    }
}

#[tokio::test]
async fn a_token_refusal_returns_only_the_identifier_and_saves_no_client() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    let failed = |code| Finished::Failed(Problem::StartAgain, Some(OAuthErrorCode::parse(code).unwrap()));
    for (attempt, code, expected) in [
        ("scopes", "invalid_scope", failed("invalid_scope")),
        ("policy", "admin_policy_enforced", failed("admin_policy_enforced")),
        ("client", "invalid_client", Finished::RejectedClient),
        ("unsafe", "visit https://example.test", Finished::Failed(Problem::StartAgain, None)),
    ] {
        server.change(|s| {
            s.token_answer = Some(serde_json::json!({
                "ok": false, "error": code, "error_description": "private", "error_uri": "https://example.test"
            }));
        });
        let mut begin = new(&server);
        begin.id = attempt.into();
        let finish = approval(&hub, &server, begin).await;
        let answer = hub.oauth_finish(&access("one"), finish).await.unwrap();
        assert_eq!(answer, expected);
        assert!(hub.oauth_clients("r".into()).await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn reconnect_uses_the_grant_even_when_the_service_approved_less_than_requested() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let server = server().await;
    server.change(|s| {
        s.challenge_scope = Some("read");
        s.server_scopes = Some(vec!["read", "write", "offline_access"]);
        s.allows = Some("read");
        s.says_allowed = tool_sign_in::SaysAllowed::WhatItAllows;
    });
    let mut request = new(&server);
    request.scopes.push("offline_access".into());
    let finish = approval(&hub, &server, request).await;
    hub.oauth_finish(&access("one"), finish).await.unwrap();

    let target = Target { existing: Some(servers(&hub)[0].rev), ..new(&server).target };
    let Review::Settings(review) = hub.oauth_inspect(target).await.unwrap() else { panic!() };
    assert_eq!(review.selected, ["read", "offline_access"]);
}
