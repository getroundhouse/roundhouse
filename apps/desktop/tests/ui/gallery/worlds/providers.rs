use protocol::model::{GhLogin, GhLoginWorks, MachineLogins, SshLogin};

use super::github_app_installed;
use super::github_gh_default;
use client_core::fake_hub::World;

fn ada_logged_in() -> GhLogin {
    GhLogin::LoggedIn { username: "ada".into(), works: GhLoginWorks::Yes }
}

fn key_of(username: &str) -> SshLogin {
    SshLogin::Key { username: username.into() }
}

fn with_this_mac(mut world: World, gh: GhLogin, ssh: SshLogin) -> World {
    let github = world.github.as_mut().expect("a hub that keeps GitHub accounts");
    github.left_to_machine = vec!["local".into()];
    world.machine_logins = Some(MachineLogins { gh: Some(gh), ssh });
    world
}

pub(in crate::gallery) fn providers_ssh() -> World {
    with_this_mac(github_gh_default(), ada_logged_in(), key_of("ada"))
}

pub(in crate::gallery) fn providers_no_key() -> World {
    with_this_mac(github_gh_default(), ada_logged_in(), SshLogin::NoKey)
}

pub(in crate::gallery) fn providers_key_differs() -> World {
    with_this_mac(github_gh_default(), ada_logged_in(), key_of("grace"))
}

pub(in crate::gallery) fn providers_gh_logged_out() -> World {
    with_this_mac(github_gh_default(), GhLogin::LoggedOut, key_of("ada"))
}

pub(in crate::gallery) fn providers_no_gh() -> World {
    with_this_mac(github_gh_default(), GhLogin::NotInstalled, key_of("ada"))
}

pub(in crate::gallery) fn providers_hub_is_a_bot() -> World {
    with_this_mac(github_app_installed(), ada_logged_in(), key_of("ada"))
}

pub(in crate::gallery) fn providers_managed() -> World {
    let mut world = providers_ssh();
    world.github.as_mut().unwrap().set_up = vec!["incus".into()];
    world
}
