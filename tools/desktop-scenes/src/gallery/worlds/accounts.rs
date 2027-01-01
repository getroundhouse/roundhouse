use protocol::event::{EventBody, ExitReason};
use protocol::fixtures::limits::share;
use protocol::fixtures::{account, claude_default, observed};
use protocol::model::limits::{A_WEEK, FIVE_HOURS, Limit};
use protocol::model::{Account, AccountDefault, AccountIdentity, AccountSource, AgentKind, HeldLogin, Reserve, Seq};
use test_hub::events::user_prompt;
use test_hub::{HOUR_MS, NOW_MS, TestHub, Turn};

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
    pub(in crate::gallery) limits: Option<Vec<Limit>>,
}

impl Heard {
    /// No agent under it has said anything of it.
    fn of(account: Account) -> Self {
        Self { account, identity: None, limits: None }
    }

    fn limited(self, limits: Vec<Limit>) -> Self {
        Self { limits: Some(limits), ..self }
    }

    fn with(self, change: impl FnOnce(Account) -> Account) -> Self {
        Self { account: change(self.account), ..self }
    }
}

/// Seeds `accounts` and their observations onto `hub`.
pub(in crate::gallery) fn hold(hub: &TestHub, accounts: Vec<Heard>) {
    for heard in accounts {
        hub.accounts().add(&heard.account);
        let id = heard.account.id;
        if let Some(identity) = heard.identity {
            hub.observe(observed::identity(id.clone(), identity));
        }
        if let Some(limits) = heard.limits {
            hub.hear_limits(id, limits);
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
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| {
        (record.account.id, record.account.source) = (Some(account.account.id.clone()), Some(AccountSource::Hub));
    });
    hold(&hub, vec![account]);
    hub
}

/// The one that has ended and the one disconnected can't be moved to, so the menu leaves them out.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn context_to_move() -> TestHub {
    let hub = context_base();
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| {
        (record.account.id, record.account.source) = (Some(work().account.id), Some(AccountSource::Hub));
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
    Heard { identity: Some(identity), ..Heard::of(account) }.limited(context_limits())
}

pub(super) fn for_tools(agent: AgentKind) -> Heard {
    let account =
        Account { login_agent: Some(agent), held_login: Some(held(NOW_MS - HOUR_MS)), ..account("tools-login-0001") };
    Heard::of(account).limited(context_limits())
}

fn context_limits() -> Vec<Limit> {
    vec![limit(FIVE_HOURS, 29, 3 * HOUR_MS), limit(A_WEEK, 4, 150 * HOUR_MS)]
}

pub(in crate::gallery) fn plan_login() -> TestHub {
    let hub = TestHub::builder().adapters_with_static_claude(agents::offers()).build();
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
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| {
        record.account.id = Some("codex-login-0001".into());
        record.account.source = Some(AccountSource::Hub);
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
    let limits = vec![limit(FIVE_HOURS, 62, 2 * HOUR_MS), limit(A_WEEK, 18, 96 * HOUR_MS)];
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
    let limits = vec![limit(FIVE_HOURS, 0, 2 * HOUR_MS), limit(A_WEEK, 36, 100 * HOUR_MS)];
    Heard::of(account).limited(limits)
}

fn contractor() -> Heard {
    let account = Account { used_at_ms: Some(NOW_MS - 12 * DAY_MS), ..added("claude-login-0004", "Contractor") };
    Heard::of(account).limited(vec![limit(A_WEEK, 71, -2 * DAY_MS)])
}

fn held(connected_at_ms: i64) -> HeldLogin {
    HeldLogin { connected_at_ms, ends_at_ms: Some(connected_at_ms + YEAR_MS) }
}

fn added(id: &str, name: &str) -> Account {
    Account { name: Some(name.to_string()), login_agent: Some(AgentKind::Claude), ..account(id) }
}

fn limit(window_minutes: u32, used_percent: u8, resets_in_ms: i64) -> Limit {
    share(window_minutes, used_percent, NOW_MS + resets_in_ms)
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
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| {
        (record.account.id, record.account.source) = (Some(personal().account.id), Some(AccountSource::Hub));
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
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| {
        (record.account.id, record.account.source, record.account.placed_automatically) =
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
    let limits = vec![limit(FIVE_HOURS, 10, 3 * HOUR_MS), limit(A_WEEK, 59, 60 * HOUR_MS)];
    Heard::of(account).limited(limits)
}

pub(in crate::gallery) fn needs_an_account() -> TestHub {
    let work = work_reserving().limited(vec![limit(FIVE_HOURS, 20, 2 * HOUR_MS), limit(A_WEEK, 78, 30 * HOUR_MS)]);
    needs_an_account_with(vec![work, personal_reserving(), side_project_out()])
}

pub(in crate::gallery) fn every_account_out() -> TestHub {
    let work = work_reserving().limited(vec![limit(FIVE_HOURS, 40, 2 * HOUR_MS), limit(A_WEEK, 100, 30 * HOUR_MS)]);
    let personal =
        personal_reserving().limited(vec![limit(FIVE_HOURS, 100, 3 * HOUR_MS), limit(A_WEEK, 70, 60 * HOUR_MS)]);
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
    let hub = super::chat_world(Turn::Interrupted, vec![user_prompt(prompt), dropped, failed]);
    let chat = hub.last_chat_id().unwrap();
    hub.set_agent(&chat, |record| record.account.needs_an_account = true);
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
    let limits = vec![limit(FIVE_HOURS, 100, 2 * HOUR_MS), limit(A_WEEK, 36, 100 * HOUR_MS)];
    Heard::of(account).limited(limits)
}
