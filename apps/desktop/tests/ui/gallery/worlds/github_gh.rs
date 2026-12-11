use protocol::fixtures::{github_account, github_user};
use protocol::model::{GithubAccount, GithubLoginKind, HeldGithubLogin, UnusableLogin};
use test_hub::{GithubAnswer, GithubScript, HOUR_MS, NOW_MS, TestHub};

use super::github::{FEB_3_MS, Named, add, add_with_token, blocking, northwind, seed_github_accounts, sending};
use super::scenarios::conversation_on;

pub(in crate::gallery) fn github_gh_offered() -> TestHub {
    let hub = TestHub::builder()
        .github_script(GithubScript {
            users: vec![("gh-ada", GithubAnswer::user(1, "ada", None))],
            ..GithubScript::default()
        })
        .build();
    seed_github_accounts(&hub);
    hub.gh().logged_in("ada", "gh-ada");
    hub
}

pub(in crate::gallery) fn github_gh_refused() -> TestHub {
    let hub = TestHub::builder()
        .github_script(GithubScript {
            users: vec![
                ("gh-ada", GithubAnswer::user(1, "ada", None)),
                ("gh-ada", GithubAnswer::status(401, Vec::new())),
            ],
            ..GithubScript::default()
        })
        .build();
    seed_github_accounts(&hub);
    hub.gh().logged_in("ada", "gh-ada");
    hub
}

pub(in crate::gallery) fn github_gh_default() -> TestHub {
    let hub = TestHub::new();
    seed_github_gh_default(&hub);
    hub
}

/// What workers are sent is seeded. The hub holds gh's token once it has read gh, which it does as gh's login is
/// connected, as it starts, and as it checks its logins each minute. Connecting it would make the account's ID and when
/// it was connected, which this world chooses, and a test's hub does neither of the others.
pub(super) fn seed_github_gh_default(hub: &TestHub) {
    conversation_on(hub);
    hub.github().clear_accounts();
    add_with_token(hub, gh_ada(), Some("gh-ada"));
    add(hub, northwind(FEB_3_MS));
    hub.github().set_settings(&sending(&gh_ada().account));
}

pub(in crate::gallery) fn github_gh_logged_out() -> TestHub {
    let reason = "ada, the default account, is gh's login, and gh on the Mac Roundhouse runs on is logged out. Until \
                  gh is logged in as ada again, Roundhouse can't read pull requests, and agents on the providers it \
                  sets up can't push. Run gh auth login, or choose another default.";
    blocked_by_gh(UnusableLogin::GhLoggedOut, reason)
}

pub(in crate::gallery) fn github_gh_other_user() -> TestHub {
    let reason = "ada, the default account, is gh's login on the Mac Roundhouse runs on, which is grace now. Until \
                  it's ada again, Roundhouse can't read pull requests, and agents on the providers it sets up can't \
                  push. Run gh auth switch --user ada, connect grace, or choose another default.";
    blocked_by_gh(UnusableLogin::GhOtherUser, reason)
}

pub(in crate::gallery) fn github_gh_unread() -> TestHub {
    let reason = "ada, the default account, is gh's login on the Mac Roundhouse runs on, which Roundhouse couldn't \
                  read lately (couldn't tell who gh is logged in to github.com as: gh took more than 15s). Until it \
                  can, Roundhouse can't read pull requests, and agents on the providers it sets up can't push. It asks \
                  gh again every minute.";
    blocked_by_gh(UnusableLogin::GhUnread, reason)
}

fn blocked_by_gh(why: UnusableLogin, reason: &str) -> TestHub {
    let hub = github_gh_default();
    hub.github().set_settings(&blocking(&gh_ada().account, why, reason));
    hub
}

fn gh_ada() -> Named {
    let held = HeldGithubLogin {
        how: GithubLoginKind::Gh,
        connected_at_ms: NOW_MS - HOUR_MS,
        ends_at_ms: None,
        needs_sign_in: false,
    };
    let account = GithubAccount { user: github_user(1), held_login: Some(held), ..github_account("github-0004") };
    Named { account, username: "ada", on: None }
}
