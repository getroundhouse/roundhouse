use gpui_kit::px;
use protocol::client::machines::{
    ChangeMachine, ChangeProvider, MachineChange, MachinesClient, ProviderChange, SaveWorkspaceScripts,
};
use protocol::model::{ProviderSettings, WorkspaceScripts};
use test_hub::TestHub;

use super::super::screens::FOCUS;
use super::common::{OPEN, PREFS, SELECT, SMALL, STUDIO, page};
use super::{Screen, Step, worlds};

const PROVIDERS: Step = Step::Click("settings-page-providers");
const NARROW: Step = Step::WindowWidth(px(980.0));
const PROJECT: Step = Step::Click("settings-page-project-repo-1");
const MACHINES: Step = Step::Click("project-providers");
const SCRIPTS: Step = Step::Click("project-scripts");
const VARIABLES: Step = Step::Click("show-variables");
const PREVIEW: Step = Step::Click("preview-provider");
const END: Step = Step::ScrollToTheEnd("settings-body");

pub(super) const EXAMPLES: &[Screen] = &[
    page(
        "local-on-studio",
        worlds::providers_project_account,
        &[
            Step::ClientSeven,
            SELECT,
            STUDIO,
            OPEN,
            PROVIDERS,
            Step::Click("provider-local"),
            Step::Click("local-credentials"),
            Step::WaitFor("local-github-project"),
        ],
    ),
    page("provider-list", farm, &[SELECT, STUDIO, OPEN, PROVIDERS]),
    page("provider-settings", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, PREFS]),
    page("provider-menu", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, PREFS, Step::Click("hub-default")]),
    page("provider-changed", switched, &[SELECT, STUDIO, OPEN, PROVIDERS, PREFS]),
    page("provider-release", switched, &[SELECT, STUDIO, OPEN, PROVIDERS, Step::OpenProvider("Release builds")]),
    page("provider-farm", switched, &[SELECT, STUDIO, OPEN, PROVIDERS]),
    page("provider-small", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, SMALL]),
    page("provider-settings-small", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, SMALL, PREFS]),
    page("provider-narrow", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, NARROW]),
    page(
        "provider-sizes-narrow",
        farm,
        &[SELECT, STUDIO, OPEN, PROVIDERS, NARROW, Step::Click("provider-remote"), Step::Click("Machine sizes")],
    ),
    page("provider-wide", farm, &[SELECT, STUDIO, OPEN, PROVIDERS, Step::WindowWidth(px(1860.0))]),
    page("project-override", project, &[SELECT, STUDIO, OPEN, PROJECT, MACHINES]),
    page("project-override-small", project, &[SELECT, STUDIO, OPEN, PROJECT, MACHINES, SMALL]),
    page("project-scripts-empty", farm, &[SELECT, STUDIO, OPEN, PROJECT, SCRIPTS, Step::WaitFor("Setup script")]),
    page("project-scripts", scripts, &[SELECT, STUDIO, OPEN, PROJECT, SCRIPTS, Step::WaitFor("Setup script")]),
    page(
        "script-variables",
        scripts,
        &[SELECT, STUDIO, OPEN, PROJECT, SCRIPTS, VARIABLES, Step::WaitFor("preview-provider"), END],
    ),
    page(
        "script-variables-local",
        scripts,
        &[SELECT, STUDIO, OPEN, PROJECT, SCRIPTS, VARIABLES, PREVIEW, Step::ClickItem("Local"), END],
    ),
    page(
        "script-variables-copy",
        scripts,
        &[
            SELECT,
            STUDIO,
            OPEN,
            PROJECT,
            SCRIPTS,
            VARIABLES,
            Step::WaitFor("preview-provider"),
            END,
            Step::Point("ROUNDHOUSE_PROVIDER_ID"),
        ],
    ),
    page(
        "script-variables-narrow",
        scripts,
        &[
            SELECT,
            STUDIO,
            OPEN,
            PROJECT,
            SCRIPTS,
            VARIABLES,
            PREVIEW,
            Step::ClickItem("Release builds, Build Studio"),
            SMALL,
            END,
        ],
    ),
    page(
        "script-project-copy",
        scripts,
        &[
            SELECT,
            STUDIO,
            OPEN,
            PROJECT,
            SCRIPTS,
            SMALL,
            VARIABLES,
            Step::WaitFor("preview-provider"),
            END,
            Step::Point("ROUNDHOUSE_PROJECT_ID"),
        ],
    ),
    page(
        "build-history-small",
        worlds::with_history,
        &[SELECT, OPEN, PROJECT, MACHINES, Step::Click("provider-remote"), Step::Click("Build history"), SMALL],
    ),
];

const RELEASE: &str = "0f623031-80f8-43a5-b379-09852f25f030";
const FARM: &str = "1842a5b7-398e-4b43-9807-3d2ced7c755b";

fn farm() -> TestHub {
    providers(false)
}
fn switched() -> TestHub {
    providers(true)
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn providers(change: bool) -> TestHub {
    let hub = TestHub::builder().with_image_provider().with_microsandbox(RELEASE).with_microsandbox(FARM).build();
    let project = hub.project("roundhouse");
    hub.workspace(&project, FOCUS);
    hub.project("timetable");
    hub.prepare_preview_sizes();
    super::machines::machine(&hub, |info| info.name = "Mac Studio".into());
    let client = hub.connect("providers").unwrap();
    let list = client.records().unwrap();
    for (id, label, project) in [(FARM, "Build farm", None), (RELEASE, "Release builds", Some(project))] {
        let provider = list.providers.iter().find(|p| p.name.as_str() == id).unwrap();
        let settings = ProviderSettings { label: Some(label.into()), project, ..Default::default() };
        client
            .call(ChangeProvider {
                name: provider.name.clone(),
                expected: Some(provider.rev),
                change: ProviderChange::Save { settings },
            })
            .unwrap();
    }
    if change {
        let list = client.records().unwrap();
        let farm = list.providers.iter().find(|p| p.name.as_str() == FARM).unwrap();
        client
            .call(ChangeProvider {
                name: farm.name.clone(),
                expected: Some(farm.rev),
                change: ProviderChange::MakeDefault,
            })
            .unwrap();
    }
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn project() -> TestHub {
    let hub = farm();
    let client = hub.connect("machines").unwrap();
    client
        .call(ChangeMachine {
            project: "repo-1".into(),
            expected: hub.projects()[0].rev,
            provider: RELEASE.into(),
            change: MachineChange::Prefer { enabled: true },
        })
        .unwrap();
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene saves scripts for the fixture project")]
fn scripts() -> TestHub {
    let hub = farm();
    let setup =
        "set -e\n./scripts/setup\nif [[ $ROUNDHOUSE_PROVIDER_ID == remote ]]; then\n  ./scripts/start-cache\nfi";
    let scripts = WorkspaceScripts { setup: setup.into(), archive: "./scripts/archive".into() };
    let expected = hub.projects()[0].rev;
    let edit = SaveWorkspaceScripts { project: "repo-1".into(), expected, scripts };
    let client = hub.connector_with_seven()(&"scripts".into()).unwrap();
    client.send(|api: MachinesClient| api.save_workspace_scripts(edit)).wait().unwrap().unwrap();
    hub
}
