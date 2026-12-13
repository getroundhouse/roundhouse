use serde_json::json;
use tool_sign_in::chatgpt::Session;

use super::super::automatic::Heard;
use super::*;
use crate::store::SessionLogin;

const AGENT: AgentKind = AgentKind::Codex;

pub(crate) fn session(client: &str, access: &str) -> Session {
    serde_json::from_value(json!({
        "registration":{"client":client, "subject":"person", "email":"ada@example.invalid"},
        "access":access, "expires_at_ms":3_600_000, "refresh":format!("synthetic-refresh-{access}"),
        "scopes":"chatgpt.tokens.use.direct", "hint":"synthetic-hint"
    }))
    .unwrap()
}

#[test]
fn two_workspaces_can_share_an_email_and_only_access_reaches_a_worker_even_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (logins, store) = logins_in(dir.path());
    let first = logins.connect_plan(AGENT, None, session("first", "first-access"), 5).unwrap();
    let second = logins.connect_plan(AGENT, None, session("second", "second-access"), 6).unwrap();
    assert_ne!(first.account.id, second.account.id);
    assert_ne!(first.account.name, second.account.name);
    assert!(first.defaults.is_some() && second.defaults.is_none());
    assert!(logins.connect_plan(AGENT, None, session("first", "duplicate"), 6).is_err());
    let kept = logins.plan(&first.account.id).unwrap();
    logins.replace_plan(&first.account.id, &kept, session("first", "renewed-access")).unwrap();
    assert!(logins.replace_plan(&first.account.id, &kept, session("first", "late")).is_err());
    drop(logins);
    drop(store);
    let store = Store::open(
        &dir.path().join("hub.db"),
        &dir.path().join("backups"),
        crate::browser_sessions::HubBrowser::of_a_test_in(dir.path()),
    )
    .unwrap();
    let reopened = Logins::new(Arc::new(store), dir.path());
    reopened.tidy().unwrap();
    for (on, expected) in
        [(SessionLogin::NoneYet, "renewed-access"), (SessionLogin::Hub(second.account.id), "second-access")]
    {
        let handed = reopened.to_hand(AGENT, &on, &Heard::default(), 9).unwrap().unwrap();
        assert_eq!(serde_json::to_value(handed.login).unwrap(), json!({"token":expected}));
        assert_eq!(handed.access_ends_at_ms, Some(3_600_000));
    }
    assert!(reopened.to_hand(AGENT, &SessionLogin::Ambient, &Heard::default(), 9).unwrap().is_none());
    let bytes = std::fs::read(dir.path().join("hub.db")).unwrap();
    for secret in ["synthetic-refresh", "synthetic-hint", "first-access", "renewed-access", "second-access"] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
}

#[test]
fn disconnect_forgets_tokens_and_a_late_sign_in_or_refresh_cannot_restore_them() {
    let dir = tempfile::tempdir().unwrap();
    let (logins, _) = logins_in(dir.path());
    let first = logins.connect_plan(AGENT, None, session("first", "first-access"), 1).unwrap();
    let id = first.account.id;
    let (before, _) = logins.returning_to(AGENT, id.clone()).unwrap();
    let kept = logins.plan(&id).unwrap();
    logins.disconnect(&id).unwrap();
    let (after, login) = logins.returning_to(AGENT, id.clone()).unwrap();
    assert!(login.is_none());
    assert!(std::fs::read_dir(dir.path().join("logins")).unwrap().next().is_none());
    assert!(logins.replace_plan(&id, &kept, session("first", "late")).is_err());
    assert!(logins.connect_plan(AGENT, Some(&before), session("first", "late"), 2).is_err());
    assert!(logins.connect_plan(AGENT, Some(&after), session("elsewhere", "other"), 3).is_err());
    assert!(logins.to_hand(AGENT, &SessionLogin::NoneYet, &Heard::default(), 4).is_err());
    let renewed = logins.connect_plan(AGENT, Some(&after), session("first", "new"), 5).unwrap();
    assert_eq!(renewed.account.id, id);
    assert!(renewed.defaults.is_none());
}
