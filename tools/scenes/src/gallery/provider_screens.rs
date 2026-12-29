use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{
    failed_test, for_images, matching_names, providers_gh_logged_out, providers_hub_is_a_bot, providers_key_differs,
    providers_managed, providers_no_gh, providers_no_key, providers_project_account, providers_ssh,
    running_with_accounts, shared, testing, with_history,
};

const FOCUSED: Step = Step::Select(FOCUS);
const OPEN: Step = Step::OpenSettings;
const PROJECT: Step = Step::Click("settings-page-project-repo-1");
const MACHINES: Step = Step::Click("project-providers");
const PROVIDERS: Step = Step::Click("settings-page-providers");
const MACHINE_READ: Step = Step::WaitFor("local-github-machine");
const PROJECT_READ: Step = Step::WaitFor("local-github-project");
const CREDENTIALS: Step = Step::Click("local-credentials");
const LOCAL: Step = Step::Click("provider-local");
const fn providers(name: &'static str, hub: fn() -> TestHub) -> Screen {
    let steps =
        &[Step::ClientSeven, Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, LOCAL, CREDENTIALS, MACHINE_READ];
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

const fn machines(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(shared), frame: Frame::Layout, steps }
}

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "settings-provider-matching-names",
        hub: Some(matching_names),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("preferences"),
            Step::Click("hub-default"),
        ],
    },
    Screen {
        name: "settings-git-account-timing",
        hub: Some(running_with_accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-git"),
            Step::Click("git-default"),
            Step::ClickItem("grace, Token"),
            Step::WaitFor("apply-github-now"),
        ],
    },
    Screen {
        name: "settings-project-github",
        hub: Some(running_with_accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-credentials"),
            Step::Click("project-github"),
        ],
    },
    Screen {
        name: "settings-project-github-timing",
        hub: Some(running_with_accounts),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-credentials"),
            Step::Click("project-github"),
            Step::ClickItem("grace, Token"),
            Step::WaitFor("apply-github-now"),
        ],
    },
    Screen {
        name: "settings-hub-providers",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, Step::Point("provider-remote")],
    },
    Screen {
        name: "settings-hub-default",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("preferences"),
            Step::Click("hub-default"),
        ],
    },
    Screen {
        name: "settings-provider-access",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::OpenProvider("Release builds"),
            Step::Click("provider-access"),
        ],
    },
    Screen {
        name: "settings-remove-provider",
        hub: Some(shared),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::OpenProvider("Release builds"),
            Step::Click("remove-provider"),
        ],
    },
    Screen {
        name: "settings-provider-connection-rename",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::OpenProvider("Release builds"),
            Step::Click("provider-name"),
            Step::Press("secondary-a"),
            Step::Type("Nightly builds"),
        ],
    },
    Screen {
        name: "settings-provider-connection",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, Step::OpenProvider("Release builds")],
    },
    Screen {
        name: "settings-local-alone",
        hub: Some(providers_ssh),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("remove-provider"),
            Step::Click("confirm-remove-provider"),
            Step::WaitFor("local-credentials"),
            CREDENTIALS,
            MACHINE_READ,
        ],
    },
    Screen {
        name: "settings-provider-testing",
        hub: Some(testing),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("test-provider"),
            Step::WaitFor("provider-testing"),
        ],
    },
    Screen {
        name: "settings-provider-test-passed",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("test-provider"),
            Step::WaitFor("provider-test-passed"),
        ],
    },
    Screen {
        name: "settings-provider-test-failed",
        hub: Some(failed_test),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("test-provider"),
            Step::WaitFor("provider-test-failed"),
        ],
    },
    Screen {
        name: "settings-provider-test-error",
        hub: Some(failed_test),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("test-provider"),
            Step::WaitFor("provider-test-failed"),
            Step::Click("provider-test-failed"),
        ],
    },
    Screen {
        name: "settings-provider-sizes",
        hub: Some(shared),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("Machine sizes"),
        ],
    },
    Screen {
        name: "settings-add-provider",
        hub: Some(shared),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, Step::Click("add-provider")],
    },
    Screen {
        name: "settings-provider-size-dialog",
        hub: Some(shared),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            Step::Click("provider-remote"),
            Step::Click("Machine sizes"),
            Step::Click("add-size"),
            Step::Click("size-name"),
            Step::Type("Build"),
            Step::Click("size-cpus"),
            Step::Type("6"),
            Step::Click("size-memory"),
            Step::Type("12"),
        ],
    },
    machines("settings-machine-providers", &[FOCUSED, OPEN, PROJECT, MACHINES, Step::Point("configure-local")]),
    machines("settings-machine-providers-hover", &[FOCUSED, OPEN, PROJECT, MACHINES, Step::Point("provider-remote")]),
    machines("settings-project-default", &[FOCUSED, OPEN, PROJECT, MACHINES, Step::Click("project-default")]),
    machines(
        "settings-workspace-size",
        &[FOCUSED, OPEN, PROJECT, MACHINES, Step::Click("provider-remote"), Step::Click("size")],
    ),
    Screen {
        name: "settings-workspace-scripts",
        hub: Some(for_images),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-scripts"),
            Step::WaitFor("Setup script"),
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
            Step::ClickItem("Custom size…"),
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
    Screen {
        name: "settings-local-project-accounts",
        hub: Some(providers_project_account),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            LOCAL,
            CREDENTIALS,
            PROJECT_READ,
        ],
    },
    Screen {
        name: "settings-local-project-accounts-narrow",
        hub: Some(providers_project_account),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROVIDERS,
            LOCAL,
            CREDENTIALS,
            PROJECT_READ,
            Step::WindowWidth(gpui_kit::px(860.0)),
        ],
    },
    providers("settings-providers", providers_ssh),
    providers("settings-providers-no-key", providers_no_key),
    providers("settings-providers-key-differs", providers_key_differs),
    providers("settings-providers-gh-logged-out", providers_gh_logged_out),
    providers("settings-providers-no-gh", providers_no_gh),
    providers("settings-providers-hub-is-a-bot", providers_hub_is_a_bot),
    Screen {
        name: "settings-providers-managed",
        hub: Some(providers_managed),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, PROVIDERS, Step::Click("provider-remote")],
    },
];
