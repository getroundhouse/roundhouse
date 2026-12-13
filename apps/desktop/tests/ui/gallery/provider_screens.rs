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

fn for_images() -> TestHub {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.workspace(&project, FOCUS);
    hub
}

fn with_history() -> TestHub {
    let hub = for_images();
    hub.prepare_preview_images(&hub.projects()[0].id);
    hub
}

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "settings-machine-providers",
        hub: Some(for_images),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Point("provider-local"),
        ],
    },
    Screen {
        name: "settings-workspace-scripts",
        hub: Some(for_images),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-local"),
            Step::Click("Setup script"),
        ],
    },
    Screen {
        name: "settings-add-size",
        hub: Some(for_images),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-remote"),
            Step::Click("size"),
            Step::ClickItem("Add size…"),
            Step::Click("size-cpus"),
            Step::Type("3"),
            Step::Click("size-memory"),
            Step::Type("6"),
        ],
    },
    Screen {
        name: "settings-build-history",
        hub: Some(with_history),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-remote"),
            Step::Click("Build history"),
        ],
    },
    Screen {
        name: "settings-build-actions",
        hub: Some(with_history),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-remote"),
            Step::Click("Build history"),
            Step::OpenBuildActions,
        ],
    },
    Screen {
        name: "settings-image-provider",
        hub: Some(for_images),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-remote"),
            Step::WaitFor("rebuild"),
        ],
    },
    Screen {
        name: "settings-image-script",
        hub: Some(for_images),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-providers"),
            Step::Click("provider-remote"),
            Step::Click("write"),
            Step::Click("Image script"),
            Step::Type("set -e\n(cd roundhouse && cargo build --locked)"),
            Step::WaitFor("save"),
        ],
    },
    providers("settings-providers", providers_ssh),
    providers("settings-providers-no-key", providers_no_key),
    providers("settings-providers-key-differs", providers_key_differs),
    providers("settings-providers-gh-logged-out", providers_gh_logged_out),
    providers("settings-providers-no-gh", providers_no_gh),
    providers("settings-providers-hub-is-a-bot", providers_hub_is_a_bot),
    providers("settings-providers-managed", providers_managed),
];
