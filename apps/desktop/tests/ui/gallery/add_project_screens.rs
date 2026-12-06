#![cfg(test)]

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, repositories_reading, repositories_seen, repositories_unread, repository_gone};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "add-project",
        spec: "sidebar/add-project.md, unconfirmed",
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
        spec: "sidebar/add-project.md, unconfirmed",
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
        spec: "sidebar/add-project.md#when-adding-fails-the-dialog-says-why-under-the-address-and-stays-open, unconfirmed",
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
        spec: "sidebar/add-project.md#the-list-says-why-it-has-no-repositories-to-show, unconfirmed",
        world: Some(repositories_reading),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("add-project"), Step::WaitFor("add-project-reading"), Step::MoveAway],
    },
    Screen {
        name: "add-project-no-account",
        spec: "sidebar/add-project.md, unconfirmed",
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
        spec: "sidebar/add-project.md#typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name, unconfirmed",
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
        spec: "sidebar/add-project.md#the-list-says-why-it-has-no-repositories-to-show, unconfirmed",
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
