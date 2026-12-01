//! Add project's dialog, in each state its rules in `sidebar.md` say: on this Mac's hub and on a paired one, with the
//! repositories its GitHub accounts can see, while they're read, with no account, with none matching the search, when
//! GitHub couldn't be read, and when the hub refuses what's added.

#![cfg(test)]

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, repositories_reading, repositories_seen, repositories_unread, repository_gone};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "add-project",
        spec: "sidebar.md",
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
        spec: "sidebar.md",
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
        spec: "sidebar.md",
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
        spec: "sidebar.md",
        world: Some(repositories_reading),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("add-project"), Step::WaitFor("add-project-reading"), Step::MoveAway],
    },
    Screen {
        name: "add-project-no-account",
        spec: "sidebar.md",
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
        spec: "sidebar.md",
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
        spec: "sidebar.md",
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
