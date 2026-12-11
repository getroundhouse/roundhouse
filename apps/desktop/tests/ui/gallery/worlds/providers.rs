use protocol::model::{GithubToken, SshLogin};
use test_hub::{GhRead, GithubAnswer, GithubScript, TestHub};

use super::github_apps::seed_github_app_installed;
use super::github_gh::seed_github_gh_default;

fn ada_logged_in() -> GhRead {
    GhRead::LoggedIn { username: "ada".into(), token: Some(GithubToken::new("gh-ada")), renews: false }
}

fn key_of(username: &str) -> SshLogin {
    SshLogin::Key { username: username.into() }
}

fn ada_script() -> GithubScript {
    GithubScript { users: vec![("gh-ada", GithubAnswer::user(1, "ada", None))], ..GithubScript::default() }
}

fn with_this_mac(seed: impl FnOnce(&TestHub), gh: GhRead, ssh: SshLogin) -> TestHub {
    let hub = match &gh {
        GhRead::LoggedIn { .. } => TestHub::builder().github_script(ada_script()).build(),
        GhRead::LoggedOut | GhRead::NotInstalled => TestHub::new(),
    };
    seed(&hub);
    hub.github().update_settings(|github| github.left_to_machine = vec!["local".into()]);
    hub.gh().set_as_agents(Ok(gh));
    hub.ssh().set(ssh);
    hub
}

pub(in crate::gallery) fn providers_ssh() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), key_of("ada"))
}

pub(in crate::gallery) fn providers_no_key() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), SshLogin::NoKey)
}

pub(in crate::gallery) fn providers_key_differs() -> TestHub {
    with_this_mac(seed_github_gh_default, ada_logged_in(), key_of("grace"))
}

pub(in crate::gallery) fn providers_gh_logged_out() -> TestHub {
    with_this_mac(seed_github_gh_default, GhRead::LoggedOut, key_of("ada"))
}

pub(in crate::gallery) fn providers_no_gh() -> TestHub {
    with_this_mac(seed_github_gh_default, GhRead::NotInstalled, key_of("ada"))
}

pub(in crate::gallery) fn providers_hub_is_a_bot() -> TestHub {
    with_this_mac(seed_github_app_installed, ada_logged_in(), key_of("ada"))
}

pub(in crate::gallery) fn providers_managed() -> TestHub {
    let hub = providers_ssh();
    hub.github().update_settings(|github| github.set_up = vec!["incus".into()]);
    hub
}
