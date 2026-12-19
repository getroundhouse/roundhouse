use gpui_kit::px;
use protocol::fixtures::claude_default;
use protocol::model::{Account, AgentKind};
use test_hub::TestHub;

use super::common::{AGENTS, CODEX, OPEN, PREFS, SELECT, SMALL, STUDIO, page};
use super::{Screen, Step, worlds};

const CLAUDE_SETTINGS: &[Step] = &[Step::ClientSeven, SELECT, OPEN, AGENTS, PREFS, Step::WaitFor("skip-checks")];
const PERSONAL: Step = Step::Click("account-claude-login-0002");
const CONNECT: Step = Step::Click("accounts-connect");
const FORM: Step = Step::WaitFor("accounts-panel");

pub(super) const EXAMPLES: &[Screen] = &[
    page("agents-personal", worlds::reserves, &[SELECT, OPEN, AGENTS, PERSONAL]),
    page("agents-automatic-settings", worlds::automatic, CLAUDE_SETTINGS),
    page(
        "agents-end",
        many,
        &[SELECT, OPEN, AGENTS, Step::WaitFor("connection-list"), Step::ScrollToTheEnd("connection-list")],
    ),
    page(
        "agents-settings-small",
        worlds::accounts,
        &[Step::ClientSeven, SELECT, OPEN, AGENTS, SMALL, PREFS, Step::WaitFor("skip-checks")],
    ),
    page("agents-blocked", worlds::accounts::expired_work, &[SELECT, OPEN, AGENTS]),
    page("agents-blocked-settings", worlds::accounts::expired_work, CLAUDE_SETTINGS),
    page("agents-single-settings", worlds::none_found, CLAUDE_SETTINGS),
    page("agents-single-small", worlds::none_found, &[SELECT, OPEN, AGENTS, SMALL]),
    page("agents-medium", worlds::reserves, &[SELECT, OPEN, AGENTS, Step::WindowWidth(px(1052.0))]),
    page("agents-small", worlds::reserves, &[SELECT, OPEN, AGENTS, Step::WindowWidth(px(720.0))]),
    page("agents-personal-small", worlds::accounts, &[SELECT, OPEN, AGENTS, SMALL, PERSONAL]),
    page("agents-renew-small", worlds::accounts, &[SELECT, OPEN, AGENTS, SMALL, PERSONAL, Step::Click("renew"), FORM]),
    page("agents-changed", changed, CLAUDE_SETTINGS),
    page("agents-empty", worlds::conversation, &[SELECT, OPEN, AGENTS]),
    page("agents-first", worlds::conversation, &[SELECT, OPEN, AGENTS, CONNECT, FORM]),
    page("agents-unknown", worlds::accounts, &[SELECT, OPEN, AGENTS, PERSONAL]),
    page("agents-connect", worlds::accounts, &[SELECT, OPEN, AGENTS, CONNECT, FORM]),
    page("agents-empty-settings", worlds::conversation, CLAUDE_SETTINGS),
    page("agents-skip-checks", skip_checks, CLAUDE_SETTINGS),
    page(
        "agents-team",
        team,
        &[Step::ClientSeven, SELECT, STUDIO, OPEN, AGENTS, CODEX, PREFS, Step::WaitFor("codex-apps")],
    ),
    page(
        "agents-team-picker",
        team,
        &[
            Step::ClientSeven,
            SELECT,
            STUDIO,
            OPEN,
            AGENTS,
            CODEX,
            PREFS,
            Step::WaitFor("codex-apps"),
            Step::Click("account-default-codex"),
        ],
    ),
    page(
        "agents-reserve-preview",
        worlds::accounts,
        &[SELECT, OPEN, AGENTS, Step::Click("reserve"), Step::WaitFor("reserve-panel"), Step::Click("reserve-25")],
    ),
    page("agents-saved", worlds::reserves, &[SELECT, OPEN, AGENTS]),
    page("agents-low-small", worlds::reserves, &[SELECT, OPEN, AGENTS, SMALL, PERSONAL]),
    page("agents-disconnected", worlds::accounts, &[SELECT, OPEN, AGENTS, Step::Click("account-claude-login-0004")]),
];

fn skip_checks() -> TestHub {
    let hub = worlds::accounts();
    hub.update_hub_settings(|s| s.allow_asked_in_full_access = Some(true));
    hub
}

fn changed() -> TestHub {
    let hub = worlds::reserves();
    hub.accounts().set_default(&claude_default(&"claude-login-0002".into()));
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene needs the login supplied by the fixture")]
fn many() -> TestHub {
    let hub = worlds::none_found();
    let records = hub.connect("list").unwrap().records().unwrap();
    let work = records.accounts.iter().find(|a| a.name.as_deref() == Some("Work")).unwrap();
    for i in 2..=10 {
        let name = Some(format!("Build team {i}"));
        hub.accounts().add(&Account { id: format!("claude-login-{i:04}").into(), name, ..work.clone() });
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene needs the Codex login supplied by the fixture")]
fn team() -> TestHub {
    let hub = worlds::with_plan();
    let records = hub.connect("plans").unwrap().records().unwrap();
    let plan = records.accounts.into_iter().find(|a| a.login_agent == Some(AgentKind::Codex)).unwrap();
    hub.accounts().add(&Account { id: "codex-login-0002".into(), name: Some("studio@example.com".into()), ..plan });
    hub
}
