use protocol::client::mcp_oauth::{Registration, Review, Saved, Settings, Setup, Target};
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
    let target = Target {
        project: "r".into(),
        server: "s".into(),
        name: "Chat".into(),
        url: "https://example.test".into(),
        existing: None,
    };
    let draft = |settings: &Settings| Draft::reviewed(target.clone(), Review::Settings(settings.clone())).unwrap();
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
