use protocol::event::{EventBody, ExitReason};
use protocol::fixtures::{account, claude_default, observed};
use protocol::model::{
    Account, AccountDefault, AccountIdentity, AccountSource, AgentKind, HeldLogin, LimitWindow, Observation, Reserve,
    Seq, SessionStatus, UsageLimit,
};
use test_hub::events::user_prompt;
use test_hub::{HOUR_MS, NOW_MS, TestHub};

use super::conversation;
use super::scenarios::context_base;

const NO_ACCOUNT_TO_SPARE: &str =
    "no account has usage to spare: each is down to what it reserves of its week, or has used all of a limit";

const DAY_MS: i64 = 24 * HOUR_MS;
/// How long the hub takes a token `claude setup-token` makes to last.
const YEAR_MS: i64 = 365 * DAY_MS;

#[derive(Clone)]
pub(in crate::gallery) struct Heard {
    pub(in crate::gallery) account: Account,
    pub(in crate::gallery) identity: Option<AccountIdentity>,
    pub(in crate::gallery) limits: Option<Vec<UsageLimit>>,
}

impl Heard {
    /// No agent under it has said anything of it.
    fn of(account: Account) -> Self {
        Self { account, identity: None, limits: None }
    }

    fn limited(self, limits: Vec<UsageLimit>) -> Self {
        Self { limits: Some(limits), ..self }
    }

    fn with(self, change: impl FnOnce(Account) -> Account) -> Self {
        Self { account: change(self.account), ..self }
    }

    fn observations(&self) -> Vec<Observation> {
        let id = &self.account.id;
        let identity = self.identity.clone().map(|identity| observed::identity(id.clone(), identity));
        let limits = self.limits.clone().map(|limits| observed::limits(id.clone(), limits));
        identity.into_iter().chain(limits).collect()
    }
}

/// Seeds `accounts` and their observations onto `hub`.
pub(in crate::gallery) fn hold(hub: &TestHub, accounts: Vec<Heard>) {
    for heard in accounts {
        hub.accounts().add(&heard.account);
        for observation in heard.observations() {
            hub.observe(observation);
        }
    }
}

pub fn accounts() -> TestHub {
    let hub = conversation();
    hold_logins(&hub);
    hub
}

pub(in crate::gallery) fn hold_logins(hub: &TestHub) {
    hold(hub, vec![found(), work(), personal(), side_project(), contractor()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
}

pub(in crate::gallery) fn expired_work() -> TestHub {
    let hub = conversation();
    let day_before_expiry = NOW_MS - 2 * DAY_MS;
    hub.clock().set(day_before_expiry);
    let expired = work().with(|a| Account { held_login: Some(held(NOW_MS - YEAR_MS - DAY_MS)), ..a });
    hold(&hub, vec![expired, personal()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub.clock().set(NOW_MS);
    hub
}

/// No login is found where the hub runs, as on a server with no login.
pub fn none_found() -> TestHub {
    let hub = conversation();
    hold(&hub, vec![work()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn context_held_login() -> TestHub {
    let hub = context_base();
    let account = Heard { limits: None, ..work() };
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        (session.account, session.account_source) = (Some(account.account.id.clone()), Some(AccountSource::Hub));
    });
    hold(&hub, vec![account]);
    hub
}

/// The one that has ended and the one disconnected can't be moved to, so the menu leaves them out.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn context_to_move() -> TestHub {
    let hub = context_base();
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        (session.account, session.account_source) = (Some(work().account.id), Some(AccountSource::Hub));
    });
    hold(&hub, vec![work(), personal(), side_project(), contractor()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub
}

pub(in crate::gallery) fn found() -> Heard {
    let identity = AccountIdentity {
        model_provider: Some("Anthropic API".to_string()),
        plan: Some("Max".to_string()),
        login: Some("Claude account".to_string()),
        email: Some("ada@example.com".to_string()),
    };
    let account = Account { used_at_ms: Some(NOW_MS - 20 * HOUR_MS), ..account("claude-0000000000000000") };
    let limits = vec![limit(LimitWindow::FiveHours, 29, 3 * HOUR_MS), limit(LimitWindow::SevenDays, 4, 150 * HOUR_MS)];
    Heard { identity: Some(identity), ..Heard::of(account) }.limited(limits)
}

pub(in crate::gallery) fn plan_login() -> TestHub {
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    super::scenarios::conversation_on(&hub);
    hold(&hub, vec![work()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub
}

pub fn with_plan() -> TestHub {
    let hub = plan_login();
    let account = Account {
        login_agent: Some(AgentKind::Codex),
        held_login: Some(HeldLogin { connected_at_ms: NOW_MS - HOUR_MS, ends_at_ms: None }),
        ..added("codex-login-0001", "ada@example.com")
    };
    hub.accounts().add(&account);
    hub.accounts().set_default(&AccountDefault { agent: AgentKind::Codex, account: account.id, automatic: false });
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn plan_usage() -> TestHub {
    let hub = with_plan();
    super::chat_servers::on_codex(&hub);
    hub.on_model_preflight(|_, _, _| Ok(super::super::codex_screens::models()));
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        session.account = Some("codex-login-0001".into());
        session.account_source = Some(AccountSource::Hub);
    });
    hub.say_context(&chat, super::scenarios::how_full());
    hub
}

fn work() -> Heard {
    let account = Account {
        held_login: Some(held(NOW_MS - 21 * DAY_MS)),
        used_at_ms: Some(NOW_MS - 9 * 60_000),
        ..added("claude-login-0001", "Work")
    };
    let limits = vec![limit(LimitWindow::FiveHours, 62, 2 * HOUR_MS), limit(LimitWindow::SevenDays, 18, 96 * HOUR_MS)];
    Heard::of(account).limited(limits)
}

fn personal() -> Heard {
    Heard::of(Account {
        held_login: Some(held(NOW_MS + 9 * DAY_MS - YEAR_MS)),
        ..added("claude-login-0002", "Personal")
    })
}

fn side_project() -> Heard {
    let account = Account {
        held_login: Some(held(NOW_MS - 3 * DAY_MS - YEAR_MS)),
        used_at_ms: Some(NOW_MS - 5 * DAY_MS),
        ..added("claude-login-0003", "Side project")
    };
    let limits = vec![limit(LimitWindow::FiveHours, 0, 2 * HOUR_MS), limit(LimitWindow::SevenDays, 36, 100 * HOUR_MS)];
    Heard::of(account).limited(limits)
}

fn contractor() -> Heard {
    let account = Account { used_at_ms: Some(NOW_MS - 12 * DAY_MS), ..added("claude-login-0004", "Contractor") };
    Heard::of(account).limited(vec![limit(LimitWindow::SevenDays, 71, -2 * DAY_MS)])
}

fn held(connected_at_ms: i64) -> HeldLogin {
    HeldLogin { connected_at_ms, ends_at_ms: Some(connected_at_ms + YEAR_MS) }
}

fn added(id: &str, name: &str) -> Account {
    Account { name: Some(name.to_string()), login_agent: Some(AgentKind::Claude), ..account(id) }
}

fn limit(window: LimitWindow, used_percent: u8, resets_in_ms: i64) -> UsageLimit {
    UsageLimit { window, model: None, used_percent, resets_at_ms: Some(NOW_MS + resets_in_ms), heard_at_ms: None }
}

pub fn reserves() -> TestHub {
    let hub = conversation();
    hold(&hub, vec![found(), work_reserving(), personal_reserving(), side_project(), contractor()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn context_in_reserve() -> TestHub {
    let hub = context_base();
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        (session.account, session.account_source) = (Some(personal().account.id), Some(AccountSource::Hub));
    });
    hold(&hub, vec![work_reserving(), personal_reserving()]);
    hub.accounts().set_default(&claude_default(&work().account.id));
    hub
}

pub fn automatic() -> TestHub {
    let hub = reserves();
    hub.accounts().set_default(&automatically());
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn context_placed_automatically() -> TestHub {
    let hub = context_base();
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| {
        (session.account, session.account_source, session.placed_automatically) =
            (Some(work().account.id), Some(AccountSource::Hub), true);
    });
    hold(&hub, vec![work_reserving(), personal_reserving()]);
    hub.accounts().set_default(&automatically());
    hub
}

fn automatically() -> AccountDefault {
    AccountDefault { automatic: true, ..claude_default(&work().account.id) }
}

fn work_reserving() -> Heard {
    work().with(|account| Account { reserve: Reserve::new(25), ..account })
}

fn personal_reserving() -> Heard {
    let account = Account {
        held_login: Some(held(NOW_MS - 40 * DAY_MS)),
        used_at_ms: Some(NOW_MS - 2 * HOUR_MS),
        reserve: Reserve::new(50),
        ..added("claude-login-0002", "Personal")
    };
    let limits = vec![limit(LimitWindow::FiveHours, 10, 3 * HOUR_MS), limit(LimitWindow::SevenDays, 59, 60 * HOUR_MS)];
    Heard::of(account).limited(limits)
}

pub(in crate::gallery) fn needs_an_account() -> TestHub {
    let work = work_reserving()
        .limited(vec![limit(LimitWindow::FiveHours, 20, 2 * HOUR_MS), limit(LimitWindow::SevenDays, 78, 30 * HOUR_MS)]);
    needs_an_account_with(vec![work, personal_reserving(), side_project_out()])
}

pub(in crate::gallery) fn every_account_out() -> TestHub {
    let work = work_reserving().limited(vec![
        limit(LimitWindow::FiveHours, 40, 2 * HOUR_MS),
        limit(LimitWindow::SevenDays, 100, 30 * HOUR_MS),
    ]);
    let personal = personal_reserving().limited(vec![
        limit(LimitWindow::FiveHours, 100, 3 * HOUR_MS),
        limit(LimitWindow::SevenDays, 70, 60 * HOUR_MS),
    ]);
    needs_an_account_with(vec![work, personal, side_project_out()])
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn needs_an_account_with(accounts: Vec<Heard>) -> TestHub {
    let prompt = "Add a retry with backoff to the webhook sender, and a test that it gives up after five tries.";
    let dropped = EventBody::PromptDropped { prompt: Seq::FIRST };
    let failed = EventBody::AgentExited {
        reason: ExitReason::StartFailed,
        code: None,
        signal: None,
        stderr_tail: vec![NO_ACCOUNT_TO_SPARE.to_string()],
    };
    let hub = super::chat_world(SessionStatus::Interrupted, vec![user_prompt(prompt), dropped, failed]);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.needs_an_account = true);
    hold(&hub, accounts);
    hub.accounts().set_default(&automatically());
    hub
}

fn side_project_out() -> Heard {
    let account = Account {
        held_login: Some(held(NOW_MS - 60 * DAY_MS)),
        used_at_ms: Some(NOW_MS - HOUR_MS),
        ..added("claude-login-0003", "Side project")
    };
    let limits =
        vec![limit(LimitWindow::FiveHours, 100, 2 * HOUR_MS), limit(LimitWindow::SevenDays, 36, 100 * HOUR_MS)];
    Heard::of(account).limited(limits)
}
