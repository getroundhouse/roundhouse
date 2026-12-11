#![cfg(test)]

use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{
    providers_gh_logged_out, providers_hub_is_a_bot, providers_key_differs, providers_managed, providers_no_gh,
    providers_no_key, providers_ssh,
};

const PROVIDERS: Step = Step::Click("settings-page-providers");
/// The page asks the hub who `gh` and the SSH key here are as it opens, and draws `gh`'s row once the hub has said.
const MACHINE_READ: Step = Step::WaitFor("providers-this-mac-gh");

const fn providers(name: &'static str, hub: fn() -> TestHub) -> Screen {
    let steps = &[Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, MACHINE_READ];
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

pub(crate) const SCREENS: &[Screen] = &[
    providers("settings-providers", providers_ssh),
    providers("settings-providers-no-key", providers_no_key),
    providers("settings-providers-key-differs", providers_key_differs),
    providers("settings-providers-gh-logged-out", providers_gh_logged_out),
    providers("settings-providers-no-gh", providers_no_gh),
    providers("settings-providers-hub-is-a-bot", providers_hub_is_a_bot),
    providers("settings-providers-managed", providers_managed),
];
