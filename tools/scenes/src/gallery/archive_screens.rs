use gpui_kit::px;
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::WorkerRequest;
use test_hub::{TestHub, WorkerAnswer};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{archived_projects, repositories_seen, several_repositories};

fn refusing() -> TestHub {
    let hub = super::worlds::streaming();
    hub.on_worker_request(|request| {
        matches!(request, WorkerRequest::RemoveWorkspace(_))
            .then(|| WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Worker, "the folder is in use"))))
    });
    hub
}

const ARCHIVE: Step = Step::Click("archive-ws-1");
const WARNING: Step = Step::WaitFor("archive-warning-ws-1");
const DRAFT: Step = Step::Type("Can you show me how the badge looks at the narrowest sidebar width?");

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "archive-notice",
        hub: Some(refusing),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), DRAFT, Step::Point("workspace-ws-1"), ARCHIVE, WARNING, Step::MoveAway],
    },
    Screen {
        name: "archive-notice-narrow",
        hub: Some(refusing),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            DRAFT,
            Step::Point("workspace-ws-1"),
            ARCHIVE,
            WARNING,
            Step::MoveAway,
            Step::Click("toggle-sidebar"),
            Step::Click("toggle-diff"),
            Step::WindowWidth(px(928.0)),
        ],
    },
    Screen {
        name: "archive-retry",
        hub: Some(refusing),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            DRAFT,
            Step::Point("workspace-ws-1"),
            ARCHIVE,
            WARNING,
            Step::Click("dismiss"),
            Step::Click("archive-warning-ws-1"),
            Step::WaitFor("retry"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "archived-projects",
        hub: Some(archived_projects),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Point("settings-heading-Projects"),
            Step::Click("settings-archived-projects"),
            Step::Point("settings-back"),
        ],
    },
    Screen {
        name: "archive-project",
        hub: Some(several_repositories),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("archive-project"),
            Step::Point("settings-back"),
        ],
    },
    Screen {
        name: "archived-projects-hover",
        hub: Some(archived_projects),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Point("settings-heading-Projects")],
    },
    Screen {
        name: "archived-projects-menu",
        hub: Some(archived_projects),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Point("settings-heading-Projects"),
            Step::Click("settings-archived-projects"),
            Step::Click("archive-more-repo-3"),
        ],
    },
    Screen {
        name: "archived-projects-empty",
        hub: Some(archived_projects),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Point("settings-heading-Projects"),
            Step::Click("settings-archived-projects"),
            Step::Click("archive-more-repo-3"),
            Step::ClickItem("Delete permanently…"),
            Step::Click("confirm"),
            Step::Click("archive-more-repo-4"),
            Step::ClickItem("Delete permanently…"),
            Step::Click("confirm"),
            Step::WaitFor("no-archived-projects"),
            Step::Point("settings-back"),
        ],
    },
    Screen {
        name: "repository-actions",
        hub: Some(several_repositories),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
            Step::Click("repository-more-repo-repo-1"),
        ],
    },
    Screen {
        name: "repository-replacement",
        hub: Some(several_repositories),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
            Step::Click("project-manage-repositories"),
            Step::WaitFor("link-in-project-repo-repo-1"),
            Step::WaitFor("github-repository-R_ledger"),
            Step::Click("in-project-repo-repo-1"),
            Step::Click("github-repository-R_ledger"),
            Step::Point("settings-back"),
        ],
    },
    Screen {
        name: "repository-required",
        hub: Some(repositories_seen),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
            Step::Click("project-manage-repositories"),
            Step::WaitFor("link-in-project-repo-repo-1"),
            Step::WaitFor("github-repository-R_ledger"),
            Step::Click("in-project-repo-repo-1"),
            Step::Point("settings-back"),
        ],
    },
];
