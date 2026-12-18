use protocol::client::mcp_oauth::{Registration, Review, Saved, Settings, Setup, Target};
use protocol::model::Rev;

use super::{Connection, Draft, Permissions, description};

fn settings() -> Settings {
    Settings {
        issuer: "https://mcp.slack.com".into(),
        setup: Setup::Registered,
        clients: vec![],
        current: None,
        offered: vec!["chat:write".into(), "users:read".into(), "users:read.email".into()],
        required: vec!["users:read".into()],
        selected: vec!["users:read".into()],
    }
}

#[test]
fn select_and_clear_only_touch_matches_and_keep_the_required_scope() {
    let mut scopes = Permissions::of(&settings());
    scopes.set(&scopes.matches("chat"), true);
    let users = scopes.matches("users:read");
    assert_eq!(users.len(), 2);
    scopes.set(&users, true);
    assert_eq!(scopes.chosen.len(), 3);
    scopes.set(&users, false);
    assert_eq!(scopes.chosen, ["users:read", "chat:write"]);
    assert_eq!(scopes.matches("EMAIL ADDRESSES"), ["users:read.email"]);
    assert_eq!(description("https://other.test", "users:read"), "users:read");
    scopes.add("one  two\nthree one").unwrap();
    assert_eq!(scopes.chosen.len(), 5);
    assert!(scopes.add("four \"five\"").is_err());
    assert_eq!(scopes.chosen.len(), 5);
}

#[test]
fn only_one_match_can_be_suggested_and_editing_keeps_the_current_choice() {
    let draft = |settings: &Settings| review(settings.clone(), None);
    let mut settings = settings();
    assert!(!draft(&settings).ready());
    for id in ["first", "second"] {
        settings.clients.push(Saved {
            registration: Registration { issuer: settings.issuer.clone(), client_id: id.into() },
            name: id.into(),
            servers: vec![],
            has_secret: false,
            revision: Rev::default(),
        });
        assert_eq!(draft(&settings).ready(), id == "first");
    }
    settings.current = Some("second".into());
    assert_eq!(draft(&settings).selected().unwrap().name, "second");
}

fn review(settings: Settings, existing: Option<Rev>) -> Draft {
    let target = Target {
        project: "r".into(),
        server: "s".into(),
        name: "Chat".into(),
        url: "https://example.test".into(),
        existing,
    };
    let connection = if existing.is_some() { Connection::Again } else { Connection::New };
    Draft::reviewed(target, Review::Settings(settings), connection).unwrap()
}

#[test]
fn a_new_server_starts_with_every_offered_and_required_permission_but_a_reconnect_keeps_the_grant() {
    for setup in [Setup::Registered, Setup::Dynamic, Setup::ClientDocument] {
        let mut server = settings();
        server.setup = setup;
        server.required.push("extra".into());
        server.selected.clone_from(&server.required);
        let new = review(server.clone(), None);
        assert_eq!(new.settings.selected, ["chat:write", "users:read", "users:read.email", "extra"]);
        assert_eq!(new.ready(), setup != Setup::Registered);
        let old = review(server, Some(Rev::default()));
        assert_eq!(old.settings.selected, ["users:read", "extra"]);
    }
}

#[test]
fn no_permissions_leaves_the_choice_to_the_service() {
    let mut server = settings();
    server.setup = Setup::Dynamic;
    server.offered.clear();
    server.required.clear();
    server.selected.clear();

    let draft = review(server, None);
    assert!(draft.ready() && draft.allows_defaults && draft.settings.selected.is_empty());
}

#[test]
fn refusals_name_only_safe_identifiers_and_offer_a_way_to_recover() {
    let mut draft = review(settings(), None);
    for code in [
        "invalid_request",
        "invalid_client",
        "unauthorized_client",
        "invalid_grant",
        "access_denied",
        "unsupported_response_type",
        "unsupported_grant_type",
        "invalid_scope",
        "server_error",
        "temporarily_unavailable",
    ] {
        let why = super::refusal(&draft, code);
        assert!(!why.contains(code) && !why.is_empty(), "{why}");
    }
    assert!(super::refusal(&draft, "policy_2").contains("Slack returned “policy_2”"));
    for bad in ["", "https://example.com", "one two", "x=secret", "error\ncode", &"a".repeat(65)] {
        assert_eq!(super::refusal(&draft, bad), super::problem(protocol::client::mcp_oauth::Problem::StartAgain));
    }
    draft.settings.selected.clone_from(&draft.settings.required);
    assert!(super::refusal(&draft, "invalid_scope").contains("administrator"));
}
