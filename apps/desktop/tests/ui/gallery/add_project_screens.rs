#![cfg(test)]

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{
    conversation, repositories_reading, repositories_seen, repositories_unread, repository_gone, several_repositories,
};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "add-project",
        hub: Some(repositories_seen),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("github-repository-R_signals"),
            Step::Click("github-repository-R_signals"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-several",
        hub: Some(repositories_seen),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("github-repository-R_signals"),
            Step::Click("add-project-name"),
            Step::Type("Northwind"),
            Step::Click("github-repository-R_signals"),
            Step::Click("github-repository-R_ledger"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "settings-project-rename",
        hub: Some(several_repositories),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-name"),
            Step::Press("secondary-a"),
            Step::Type("Northwind"),
        ],
    },
    Screen {
        name: "settings-project-general",
        hub: Some(several_repositories),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::OpenSettings, Step::Click("settings-page-project-repo-1")],
    },
    Screen {
        name: "settings-project",
        hub: Some(several_repositories),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
        ],
    },
    Screen {
        name: "project-repositories",
        hub: Some(several_repositories),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-project-repo-1"),
            Step::Click("project-repositories"),
            Step::Click("project-manage-repositories"),
            Step::WaitFor("github-repository-R_ledger"),
            Step::Click("github-repository-R_ledger"),
            Step::Point("settings-back"),
        ],
    },
    Screen {
        name: "new-workspace-repository",
        hub: Some(several_repositories),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Click("new-workspace-repository"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-remote",
        hub: Some(repositories_seen),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::OnAPairedHub,
            Step::Click("add-project"),
            Step::WaitFor("github-repository-R_signals"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-failed",
        hub: Some(repository_gone),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("github-repository-R_signals"),
            Step::Click("github-repository-R_signals"),
            Step::Click("add-project-confirm"),
            Step::WaitFor("add-project-failure"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-reading",
        hub: Some(repositories_reading),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("add-project"), Step::WaitFor("add-project-reading"), Step::MoveAway],
    },
    Screen {
        name: "add-project-no-account",
        hub: Some(conversation),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("add-project-no-account"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-no-match",
        hub: Some(repositories_seen),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("github-repository-R_signals"),
            Step::Type("timber"),
            Step::WaitOutTyping,
            Step::WaitFor("add-project-none"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "add-project-unread",
        hub: Some(repositories_unread),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("add-project-unlisted"),
            Step::MoveAway,
        ],
    },
];
