use protocol::fixtures::{github_account, github_sign_in, github_user, observed};
use protocol::model::{
    GithubAccount, GithubLoginKind, GithubSettings, GithubSignInStatus, HeldGithubLogin, Observation, Observed, Rev,
    SentCredential, UnusableLogin,
};
use test_hub::{GithubAnswer, GithubScript, HOUR_MS, NOW_MS, TestHub};

use super::conversation;
use super::scenarios::conversation_on;

const DAY_MS: i64 = 24 * HOUR_MS;
/// 3 PM in UTC, when a fine-grained token made for 90 days ends.
pub(super) const FEB_3_MS: i64 = 1_801_666_800_000;
/// 3 PM in UTC, three days before the pictures are taken.
const OCT_29_MS: i64 = 1_793_286_000_000;

pub(super) struct Named {
    pub(super) account: GithubAccount,
    pub(super) username: &'static str,
    pub(super) on: Option<&'static str>,
}

/// Replaces any GitHub accounts on `hub` with `accounts` and seeds their observations.
pub(super) fn hold(hub: &TestHub, accounts: Vec<Named>) {
    hub.github().clear_accounts();
    for account in accounts {
        add(hub, account);
    }
}

pub(super) fn add(hub: &TestHub, named: Named) {
    add_with_token(hub, named, None);
}

pub(super) fn add_with_token(hub: &TestHub, named: Named, token: Option<&str>) {
    let Named { account, username, on } = named;
    match token {
        Some(token) => hub.github().add_account_with_token(&account, token),
        None => hub.github().add_account(&account),
    };
    hub.observe(observed::username(account.id.clone(), username));
    if let Some(on) = on {
        hub.observe(observed::installed_on(account.id.clone(), on));
    }
}

pub(super) fn seed_github_accounts(hub: &TestHub) {
    conversation_on(hub);
    hold(hub, vec![ada(), northwind(FEB_3_MS), grace()]);
    hub.github().set_default(&ada().account.id);
}

pub(in crate::gallery) fn github_accounts() -> TestHub {
    let hub = TestHub::new();
    seed_github_accounts(&hub);
    hub
}

/// Grace's username isn't known, as after an update emptied the cache, so her row is named by her user's number and
/// listed after the named ones.
pub(in crate::gallery) fn github_unnamed() -> TestHub {
    let hub = github_accounts();
    let username = Observed::NotKnown;
    hub.observe(Observation::GithubUsername { account: grace().account.id, username, rev: Rev::default() });
    hub
}

/// A hub with no GitHub account says so itself.
pub(in crate::gallery) fn no_github_accounts() -> TestHub {
    conversation()
}

pub(in crate::gallery) fn github_no_default() -> TestHub {
    let hub = conversation();
    hold(&hub, vec![ada(), northwind(FEB_3_MS)]);
    hub
}

/// `ada_northwind` was chosen four days ago, while its token worked, and the token ended a day after. The hub works out
/// again what workers are sent as it checks its logins each minute, which a test's hub doesn't, so it's asked to here.
pub(in crate::gallery) fn github_default_ended() -> TestHub {
    let hub = conversation();
    hold(&hub, vec![ada(), northwind(OCT_29_MS)]);
    let now = hub.clock().now_ms();
    hub.clock().set(now - 4 * DAY_MS);
    hub.github().set_default(&northwind(OCT_29_MS).account.id);
    hub.clock().set(now);
    hub.github().update_settings(|github| github.sent = None);
    hub
}

pub(in crate::gallery) fn github_signing_in() -> TestHub {
    let hub = github_accounts();
    let mut waiting = github_sign_in("github-sign-in-0001");
    if let GithubSignInStatus::Waiting { code_ends_at_ms, .. } = &mut waiting.status {
        *code_ends_at_ms = NOW_MS + 15 * 60_000;
    }
    hub.github().add_sign_in(&waiting);
    hub
}

pub(in crate::gallery) fn github_sign_in_refused() -> TestHub {
    github_sign_in_with(GithubScript {
        codes: vec![GithubAnswer::code("dev-1", 900, 0)],
        polls: vec![("dev-1", vec![GithubAnswer::device_flow_error("access_denied")])],
        ..GithubScript::default()
    })
}

pub(in crate::gallery) fn github_sign_in_approved() -> TestHub {
    github_sign_in_with(GithubScript {
        codes: vec![GithubAnswer::code("dev-1", 900, 0)],
        polls: vec![("dev-1", vec![GithubAnswer::granted("tok-ada-new", "ref-ada-new")])],
        users: vec![("tok-ada-new", GithubAnswer::user(1, "ada", None))],
        ..GithubScript::default()
    })
}

fn github_sign_in_with(script: GithubScript) -> TestHub {
    let hub = TestHub::builder().github_script(script).build();
    seed_github_accounts(&hub);
    hub
}

pub(super) fn sending(account: &GithubAccount) -> GithubSettings {
    let sent = SentCredential::Account { account: account.id.clone() };
    GithubSettings {
        account: Some(account.id.clone()),
        sent: Some(sent),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    }
}

pub(super) fn blocking(account: &GithubAccount, why: UnusableLogin, reason: &str) -> GithubSettings {
    let sent = SentCredential::Blocked { account: account.id.clone(), why, reason: reason.to_string() };
    GithubSettings {
        account: Some(account.id.clone()),
        sent: Some(sent),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    }
}

pub(super) fn ada() -> Named {
    held(
        "github-0001",
        1,
        "ada",
        HeldGithubLogin {
            how: GithubLoginKind::SignIn,
            connected_at_ms: NOW_MS - 21 * DAY_MS,
            ends_at_ms: Some(NOW_MS + 6 * HOUR_MS),
            needs_sign_in: false,
        },
    )
}

pub(super) fn northwind(ends_at_ms: i64) -> Named {
    held(
        "github-0002",
        2,
        "ada_northwind",
        HeldGithubLogin {
            how: GithubLoginKind::Token,
            connected_at_ms: ends_at_ms - 90 * DAY_MS,
            ends_at_ms: Some(ends_at_ms),
            needs_sign_in: false,
        },
    )
}

fn grace() -> Named {
    let ended = HeldGithubLogin {
        how: GithubLoginKind::Token,
        connected_at_ms: OCT_29_MS - 90 * DAY_MS,
        ends_at_ms: Some(OCT_29_MS),
        needs_sign_in: false,
    };
    held("github-0003", 3, "grace", ended)
}

fn held(id: &str, user: u64, name: &'static str, held: HeldGithubLogin) -> Named {
    let account = GithubAccount { user: github_user(user), held_login: Some(held), ..github_account(id) };
    Named { account, username: name, on: None }
}
