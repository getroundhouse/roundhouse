use protocol::fixtures::account;
use protocol::model::limits::Limit;
use protocol::model::{Account, AccountId, AgentKind, HeldLogin, LimitWindow, Reserve, UsageLimit};

use super::super::automatic::{Candidate, choose};

const NOW: i64 = 1_000_000_000;
const HOUR: i64 = 60 * 60 * 1000;

#[derive(Clone)]
struct Login {
    account: Account,
    limits: Vec<Limit>,
}

impl Login {
    fn with(self, change: impl FnOnce(Account) -> Account) -> Self {
        Self { account: change(self.account), ..self }
    }
}

fn added(id: &str, limits: Vec<UsageLimit>) -> Login {
    let held = HeldLogin { connected_at_ms: 0, ends_at_ms: None };
    let account = Account { login_agent: Some(AgentKind::Claude), held_login: Some(held), ..account(id) };
    let limits = limits.into_iter().filter_map(|limit| crate::hub::from_fixed_windows(&limit)).collect();
    Login { account, limits }
}

fn limit(window: LimitWindow, left: u8, hours: i64) -> UsageLimit {
    UsageLimit {
        window,
        model: None,
        used_percent: 100 - left,
        resets_at_ms: Some(NOW + hours * HOUR),
        heard_at_ms: None,
    }
}

fn week(left: u8, hours: i64) -> UsageLimit {
    limit(LimitWindow::SevenDays, left, hours)
}

fn chosen(accounts: &[(Login, usize)]) -> Option<AccountId> {
    let candidates: Vec<Candidate<'_>> = accounts
        .iter()
        .map(|(login, working)| Candidate { account: &login.account, limits: &login.limits, working: *working })
        .collect();
    choose(AgentKind::Claude, &candidates, NOW).cloned()
}

fn id(name: &str) -> AccountId {
    AccountId::from(name)
}

#[test]
fn the_account_with_the_most_of_its_week_to_spare_for_each_hour_left_is_chosen() {
    let soon = added("soon", vec![week(40, 24)]);
    let later = added("later", vec![week(60, 144)]);
    let unheard = added("unheard", Vec::new());
    let started_again = added("started-again", vec![week(5, -1)]);

    assert_eq!(chosen(&[(later.clone(), 0), (soon.clone(), 0)]), Some(id("soon")), "40% for a day beats 60% for six");
    assert_eq!(chosen(&[(later.clone(), 0), (unheard, 0)]), Some(id("unheard")), "all of a week no agent has heard");
    assert_eq!(
        chosen(&[(later.clone(), 0), (started_again, 0)]),
        Some(id("started-again")),
        "all of a week started again"
    );
    let reserving = soon.clone().with(|account| Account { reserve: Reserve::new(35), ..account });
    assert_eq!(chosen(&[(reserving, 0), (later.clone(), 0)]), Some(id("later")), "5% beyond the reserve, for a day");
    assert_eq!(chosen(&[(soon.clone(), 4), (later.clone(), 0)]), Some(id("later")), "a day's 40% shared by five chats");
    let twin = later.clone().with(|account| Account { id: "twin".into(), ..account });
    assert_eq!(chosen(&[(later.clone(), 1), (twin.clone(), 0)]), Some(id("twin")), "the same to spare, fewer at work");
    assert_eq!(chosen(&[(twin, 0), (later.clone(), 0)]), Some(id("later")), "the same again goes to the first by ID");
    let last_minutes = added("last-minutes", vec![UsageLimit { resets_at_ms: Some(NOW + HOUR / 10), ..week(10, 0) }]);
    let two_hours = added("two-hours", vec![week(50, 2)]);
    assert_eq!(
        chosen(&[(last_minutes, 0), (two_hours, 0)]),
        Some(id("two-hours")),
        "a week's last minutes count as an hour"
    );
}

#[test]
fn an_account_with_nothing_to_spare_or_whose_login_cant_be_used_is_never_chosen() {
    let out = added("out", vec![limit(LimitWindow::FiveHours, 0, 2), week(90, 100)]);
    let in_reserve = added("in-reserve", vec![week(50, 24)]).with(|a| Account { reserve: Reserve::new(50), ..a });
    let all_reserved = added("all-reserved", Vec::new()).with(|a| Account { reserve: Some(Reserve::ALL), ..a });
    let ended_at_now = Some(HeldLogin { connected_at_ms: 0, ends_at_ms: Some(NOW) });
    let ended = added("ended", Vec::new()).with(|a| Account { held_login: ended_at_now, ..a });
    let disconnected = added("disconnected", Vec::new()).with(|a| Account { held_login: None, ..a });
    let found = added("found", Vec::new()).with(|a| Account { login_agent: None, ..a });
    let codex = added("codex", Vec::new()).with(|a| Account { login_agent: Some(AgentKind::Codex), ..a });
    let none: Vec<(Login, usize)> =
        [out, in_reserve, all_reserved, ended, disconnected, found, codex].into_iter().map(|a| (a, 0)).collect();

    assert_eq!(chosen(&none), None);
    let out_again = added("out-again", vec![limit(LimitWindow::FiveHours, 0, -1), week(1, 100)]);
    assert_eq!(chosen(&[(out_again, 0)]), Some(id("out-again")), "a limit used up that has started again since");
}

#[test]
fn a_models_week_used_up_puts_its_account_out_and_is_never_taken_for_the_accounts_week() {
    let of_fable = |left| UsageLimit {
        window: LimitWindow::ModelSevenDays,
        model: Some(protocol::model::ModelLabel::new("Fable")),
        ..week(left, 100)
    };
    let models_out = added("models-out", vec![week(90, 100), of_fable(0)]);
    let models_low = added("models-low", vec![week(90, 100), of_fable(1)]);
    let weeks_low = added("weeks-low", vec![week(20, 100), of_fable(99)]);

    assert_eq!(chosen(&[(models_out, 0)]), None);
    assert_eq!(
        chosen(&[(weeks_low, 0), (models_low, 0)]),
        Some(id("models-low")),
        "what's left of the account's week decides, whatever is left of a model's"
    );
}
