use desktop::dictating::STATUS;
use desktop::workspace_pane::{MICROPHONE, TURN_ON};
use protocol::model::SessionStatus;
use spec_screens::{chats, question_chats};

use super::frame::{COMPOSER, DICTATION_CARD, Frame, QUESTION, QUEUE};
use super::screens::FOCUS;
use super::steps::{DictateWith, Screen, Step, Target};
use super::worlds::{chat_world, conversation, queued};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "comment-dictation",
        hub: Some(super::worlds::diff),
        frame: super::frame::FILE,
        steps: &[
            Step::Select(FOCUS),
            Step::OpenFile("crates/protocol/src/model.rs"),
            Step::StartComment(35),
            Step::Type("Could we keep the status visible?"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "let the name shrink before hiding the indicator",
                shows: "let the name shrink before hiding the",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "dictation",
        hub: Some(conversation),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::Type("In the sidebar,"),
            Step::Dictate {
                with: DictateWith::Microphone,
                said: "let the name shrink and keep the badge",
                shows: "let the name shrink and keep the",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "new-workspace-dictation",
        hub: Some(|| super::worlds::with_opus_draft(conversation())),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("new-in-repo-1"),
            Step::Type("In the sidebar,"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "let the name shrink and keep the badge",
                shows: "let the name shrink and keep the",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "queued-edit-dictation",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("queued-queued-2"), shows: "edit-queued-queued-2" },
            Step::Click("edit-queued-queued-2"),
            Step::Press("secondary-a"),
            Step::Type("Check roundhouse://workspace/ws-1 for tests, then"),
            Step::Dictate { with: DictateWith::Keys, said: "open a draft pull request", shows: "open a draft pull" },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "question-dictation",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, question_chats::question())),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("question-other"),
            Step::Type("Keep it in the hub."),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "let every client read the same state",
                shows: "let every client read the same",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "questions-dictation",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, question_chats::questions())),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("question-dot-1"),
            Step::Click("question-answer-0"),
            Step::Click("question-other"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "show merged until the workspace is archived",
                shows: "show merged until the workspace is",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "approval-dictation",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, chats::approval())),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("question-other"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "read how the sidebar gets its records first",
                shows: "read how the sidebar gets its records",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "written-answer-dictation",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, question_chats::written_answer())),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("question-other"),
            Step::Dictate {
                with: DictateWith::Keys,
                said: "keep the last state until the hub returns",
                shows: "keep the last state until the hub",
            },
            Step::MoveAway,
        ],
    },
    Screen {
        name: "dictation-offer",
        hub: Some(conversation),
        frame: DICTATION_CARD,
        steps: &[Step::Select(FOCUS), Step::Click(MICROPHONE), Step::WaitFor(TURN_ON), Step::MoveAway],
    },
    Screen {
        name: "dictation-not-ready",
        hub: Some(conversation),
        frame: DICTATION_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::StallDictationDownload,
            Step::OpenSettings,
            Step::Click("settings-page-voice"),
            Step::Click("settings-dictation"),
            Step::ClickItem("On"),
            Step::WaitFor(STATUS),
            Step::Press("escape"),
            Step::Click(MICROPHONE),
            Step::WaitFor(STATUS),
            Step::MoveAway,
        ],
    },
];
