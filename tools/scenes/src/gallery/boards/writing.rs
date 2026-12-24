//! Keep the same chat draft as focus moves or a recording ends.

use gpui_kit::px;
use look::Region;
use protocol::event::EventBody;
use protocol::model::SessionStatus;
use spec_screens::question_chats;
use test_hub::TestHub;

use super::super::frame::{COMPOSER, Part};
use super::super::steps::{DictateWith, Target};
use super::common::SELECT;
use super::{Frame, Screen, Step, worlds};

const NARROW: Step = Step::WindowWidth(px(512.0));
const AWAY: Step = Step::Point("toggle-sidebar");
const DRAFT: Step = Step::Type("Show the branch name beside it, too.");
const COMPOSER_ONLY: Frame = Frame::Exactly(Part::Region(Region::Composer), &[]);
const START: Step = Step::Type("The sidebar is narrow.");
const SPEAK: Step = Step::Dictate {
    with: DictateWith::Microphone,
    said: "let the name shrink and keep the badge",
    shows: "let the name shrink and keep the",
};

fn question() -> TestHub {
    let mut events = question_chats::in_chat();
    if let Some(EventBody::QuestionAsked { questions, .. }) = events.last_mut() {
        questions.truncate(1);
    }
    worlds::chat_world(SessionStatus::Idle, events)
}

pub(super) const EXAMPLES: &[Screen] = &[
    Screen {
        name: "writing-message",
        hub: Some(question),
        frame: COMPOSER_ONLY,
        steps: &[SELECT, NARROW, DRAFT, AWAY],
    },
    Screen {
        name: "writing-answer",
        hub: Some(question),
        frame: COMPOSER_ONLY,
        steps: &[SELECT, NARROW, DRAFT, Step::Click("write"), AWAY],
    },
    Screen {
        name: "writing-in-chat",
        hub: Some(worlds::queued),
        frame: COMPOSER_ONLY,
        steps: &[SELECT, NARROW, DRAFT, AWAY],
    },
    Screen {
        name: "writing-above-chat",
        hub: Some(worlds::queued),
        frame: COMPOSER_ONLY,
        steps: &[
            SELECT,
            NARROW,
            DRAFT,
            Step::Hover { on: Target::Id("queued-queued-2"), shows: "edit-queued-queued-2" },
            Step::Click("edit-queued-queued-2"),
            AWAY,
        ],
    },
    speech("writing-typed", &[SELECT, NARROW, START, AWAY]),
    speech("writing-listening", &[SELECT, NARROW, START, SPEAK, AWAY]),
    speech("writing-finished", &[SELECT, NARROW, START, SPEAK, Step::Click("dictation-stop"), AWAY]),
    speech("writing-canceled", &[SELECT, NARROW, START, SPEAK, Step::Press("escape"), AWAY]),
];

const fn speech(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(worlds::conversation), frame: COMPOSER, steps }
}
