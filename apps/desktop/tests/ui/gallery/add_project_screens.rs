#![cfg(test)]

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, repositories_reading, repositories_seen, repositories_unread, repository_gone};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "add-project",
        world: Some(repositories_seen),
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
        name: "add-project-remote",
        world: Some(repositories_seen),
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
        world: Some(repository_gone),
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
        world: Some(repositories_reading),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("add-project"), Step::WaitFor("add-project-reading"), Step::MoveAway],
    },
    Screen {
        name: "add-project-no-account",
        world: Some(conversation),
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
        world: Some(repositories_seen),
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
        world: Some(repositories_unread),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("add-project"),
            Step::WaitFor("add-project-unlisted"),
            Step::MoveAway,
        ],
    },
];
