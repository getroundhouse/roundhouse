use protocol::client::mcp_oauth::{OAuthErrorCode, Registration, Review, Saved, Settings, Setup, Target};
use protocol::model::Rev;

use super::{Draft, Permissions, description};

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
    let draft = |settings: &Settings| review(settings.clone());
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

fn review(settings: Settings) -> Draft {
    let target = Target {
        project: "r".into(),
        server: "s".into(),
        name: "Chat".into(),
        url: "https://example.test".into(),
        existing: None,
    };
    Draft::reviewed(target, Review::Settings(settings)).unwrap()
}

#[test]
fn a_draft_preserves_the_hubs_selection_and_shows_scopes_the_server_didnt_list() {
    let mut server = settings();
    server.required.push("extra".into());
    server.selected.push("extra".into());

    let draft = review(server);
    assert_eq!(draft.settings.offered, ["chat:write", "users:read", "users:read.email", "extra"]);
    assert_eq!(draft.settings.selected, ["users:read", "extra"]);
}

#[test]
fn no_permissions_leaves_the_choice_to_the_service() {
    let mut server = settings();
    server.setup = Setup::Dynamic;
    server.offered.clear();
    server.required.clear();
    server.selected.clear();

    let draft = review(server);
    assert!(draft.ready() && draft.allows_defaults && draft.settings.selected.is_empty());
}

#[test]
fn refusals_explain_standard_codes_and_name_provider_codes() {
    let draft = review(settings());
    let refused = |code| super::refusal(&draft, &OAuthErrorCode::parse(code).unwrap());
    for code in [
        "invalid_request",
        "unauthorized_client",
        "invalid_grant",
        "access_denied",
        "unsupported_response_type",
        "unsupported_grant_type",
        "invalid_scope",
        "server_error",
        "temporarily_unavailable",
    ] {
        let why = refused(code);
        assert!(!why.contains(code) && !why.is_empty(), "{why}");
    }
    assert!(refused("unapproved_scope").contains("Slack returned “unapproved_scope”"));
    assert!(refused("invalid_scope").contains("administrator"));
}
