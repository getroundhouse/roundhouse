use client_core::fake_hub::{HOUR_MS, NOW_MS, World};
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::{github_app, github_user, observed};
use protocol::model::{
    GithubAccount, GithubAppId, GithubAppSaid, GithubInstallation, GithubInstallationId, GithubLoginKind, GithubUser,
    GithubUserId, HeldGithubLogin, UnusableLogin,
};

use super::github::{Named, add, blocking, github_accounts, sending};

pub(in crate::gallery) fn github_app_installed() -> World {
    let mut world = github_accounts();
    let bot = installation();
    world.github = Some(sending(&bot.account));
    add(&mut world, bot);
    made(&mut world);
    world
}

/// Only the hub can say it blocks every worker, since the installation's record says nothing of its token's end.
pub(in crate::gallery) fn github_app_renewing() -> World {
    let mut world = github_app_installed();
    let reason = "The token of ada-roundhouse[bot], the default account, installed on adalabs, has ended, and \
                  Roundhouse is making another. Until it has, Roundhouse can't read pull requests, and agents on the \
                  providers it sets up can't push. It tries every minute until GitHub answers. If this goes on, check \
                  the app is still on GitHub, or choose another default.";
    world.github = Some(blocking(&installation().account, UnusableLogin::Renewing, reason));
    world
}

pub(in crate::gallery) fn github_app_not_installed() -> World {
    let mut world = github_accounts();
    made(&mut world);
    world
}

pub(in crate::gallery) fn github_app_not_looked() -> World {
    let mut world = github_app_not_installed();
    world.app_look_refused = Some(ApiError::new(ErrorCode::Unavailable, "GitHub didn't answer in time"));
    world
}

fn adalabs() -> GithubUser {
    GithubUser { id: GithubUserId::new(7), name: "adalabs".into() }
}

/// Adds an app named as the panel names it by default for `ada`.
fn made(world: &mut World) {
    world.github_apps = vec![github_app(9)];
    let said = GithubAppSaid { slug: "ada-roundhouse".into(), name: "ada-roundhouse".to_string(), owner: adalabs() };
    world.observe(observed::app_said(9, said));
    world.observe(observed::app_bot(9, bot()));
}

fn bot() -> GithubUser {
    GithubUser { id: GithubUserId::new(41), name: "ada-roundhouse[bot]".into() }
}

/// The hub makes its token from the app's key, an hour at a time, so its record says no end.
fn installation() -> Named {
    let account = GithubAccount {
        id: "github-0004".into(),
        user: github_user(bot().id.get()),
        held_login: Some(HeldGithubLogin {
            how: GithubLoginKind::App,
            connected_at_ms: NOW_MS - 48 * HOUR_MS,
            ends_at_ms: None,
            needs_sign_in: false,
        }),
        installation: Some(GithubInstallation {
            app: GithubAppId::new(9),
            id: GithubInstallationId::new(50_001),
            on: github_user(adalabs().id.get()),
        }),
        rev: protocol::model::Rev::default(),
    };
    Named { account, username: "ada-roundhouse[bot]", on: Some("adalabs") }
}
