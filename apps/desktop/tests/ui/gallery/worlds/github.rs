use client_core::fake_hub::{HOUR_MS, NOW_MS, World};
use protocol::fixtures::{github_account, github_sign_in, github_user, observed};
use protocol::model::{
    GithubAccount, GithubLoginKind, GithubSettings, GithubSignInStatus, HeldGithubLogin, Observation, Observed, Rev,
    SentCredential, UnusableLogin,
};

use super::conversation;

const DAY_MS: i64 = 24 * HOUR_MS;
/// 3 PM in UTC, when a fine-grained token made for 90 days ends.
pub(super) const FEB_3_MS: i64 = 1_801_666_800_000;
/// 3 PM in UTC, three days before the pictures are taken.
const OCT_29_MS: i64 = 1_793_286_000_000;

pub(in crate::gallery) struct Named {
    pub(in crate::gallery) account: GithubAccount,
    pub(in crate::gallery) username: &'static str,
    pub(in crate::gallery) on: Option<&'static str>,
}

/// Has the world hold `accounts`, in place of any it held.
pub(in crate::gallery) fn hold(world: &mut World, accounts: Vec<Named>) {
    world.github_accounts.clear();
    for account in accounts {
        add(world, account);
    }
}

pub(in crate::gallery) fn add(world: &mut World, named: Named) {
    let Named { account, username, on } = named;
    world.observe(observed::username(account.id.clone(), username));
    if let Some(on) = on {
        world.observe(observed::installed_on(account.id.clone(), on));
    }
    world.github_accounts.push(account);
}

pub(in crate::gallery) fn github_accounts() -> World {
    let mut world = conversation();
    world.github = Some(sending(&ada().account));
    hold(&mut world, vec![ada(), northwind(FEB_3_MS), grace()]);
    world
}

/// Grace's username isn't known, as after an update emptied the cache, so her row is named by her user's number and
/// listed after the named ones.
pub(in crate::gallery) fn github_unnamed() -> World {
    let mut world = github_accounts();
    let username = Observed::NotKnown;
    world.observe(Observation::GithubUsername { account: grace().account.id, username, rev: Rev::new(1) });
    world
}

pub(in crate::gallery) fn no_github_accounts() -> World {
    let mut world = conversation();
    let reason = "Roundhouse has no GitHub account. Until one is connected, Roundhouse can't read pull requests, and \
                  agents on the providers it sets up can't push. Connect one in Roundhouse's Settings, such as gh's \
                  login on the machine Roundhouse runs on.";
    let sent = SentCredential::NoAccount { reason: reason.to_string() };
    world.github =
        Some(GithubSettings { account: None, sent: Some(sent), left_to_machine: Vec::new(), set_up: Vec::new() });
    world
}

pub(in crate::gallery) fn github_no_default() -> World {
    let mut world = conversation();
    let reason = "Roundhouse has no default GitHub account. Until one is chosen, Roundhouse can't read pull requests, \
                  and agents on the providers it sets up can't push. Make one the default in Roundhouse's Settings, or \
                  connect another.";
    let sent = SentCredential::NoAccount { reason: reason.to_string() };
    world.github =
        Some(GithubSettings { account: None, sent: Some(sent), left_to_machine: Vec::new(), set_up: Vec::new() });
    hold(&mut world, vec![ada(), northwind(FEB_3_MS)]);
    world
}

pub(in crate::gallery) fn github_default_ended() -> World {
    let mut world = conversation();
    let reason = "The token of ada_northwind, the default account, has ended. Until it's renewed, Roundhouse can't \
                  read pull requests, and agents on the providers it sets up can't push. Renew it, or choose another \
                  default.";
    world.github = Some(blocking(&northwind(OCT_29_MS).account, UnusableLogin::Ended, reason));
    hold(&mut world, vec![ada(), northwind(OCT_29_MS)]);
    world
}

pub(in crate::gallery) fn github_signing_in() -> World {
    let mut world = github_accounts();
    let mut waiting = github_sign_in("github-sign-in-0001");
    if let GithubSignInStatus::Waiting { code_ends_at_ms, .. } = &mut waiting.status {
        *code_ends_at_ms = NOW_MS + 15 * 60_000;
    }
    world.github_sign_ins = vec![waiting];
    world
}

pub(in crate::gallery) fn github_signing_in_to(status: GithubSignInStatus) -> World {
    let mut world = github_accounts();
    world.sign_in_answer = Some(status);
    world
}

pub(in crate::gallery) fn sending(account: &GithubAccount) -> GithubSettings {
    let sent = SentCredential::Account { account: account.id.clone() };
    GithubSettings {
        account: Some(account.id.clone()),
        sent: Some(sent),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    }
}

pub(in crate::gallery) fn blocking(account: &GithubAccount, why: UnusableLogin, reason: &str) -> GithubSettings {
    let sent = SentCredential::Blocked { account: account.id.clone(), why, reason: reason.to_string() };
    GithubSettings {
        account: Some(account.id.clone()),
        sent: Some(sent),
        left_to_machine: Vec::new(),
        set_up: Vec::new(),
    }
}

pub(in crate::gallery) fn ada() -> Named {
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
