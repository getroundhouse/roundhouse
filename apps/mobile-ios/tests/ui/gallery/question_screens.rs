#![cfg(test)]

use spec_screens::question_chats;

use super::screens::{Hub, Screen, Step};
use super::worlds;

pub(super) const QUESTIONS: &[Screen] = &[
    Screen {
        name: "question-in-chat",
        hub: Hub::Holds(worlds::question_in_chat),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen {
        name: "answered-in-chat",
        hub: Hub::Holds(worlds::answered_in_chat),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap(question_chats::FAILED_CHECK)],
    },
    Screen {
        name: "questions-further-up",
        hub: Hub::Holds(worlds::questions_further_up),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW)],
    },
    Screen { name: "question", hub: Hub::Holds(worlds::asking), steps: &[Step::OpenChat(worlds::FOCUS_ROW)] },
];
