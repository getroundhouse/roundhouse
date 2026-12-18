use look::Region;
use spec_screens::chats;
use test_hub::TestHub;

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, queued, streaming};

const STEPS: Frame = Frame::Around(Part::Region(Region::Steps), &[Part::Region(Region::Composer)]);
const STEPS_WITH_QUEUE: Frame =
    Frame::Around(Part::Region(Region::Steps), &[Part::Region(Region::Queue), Part::Region(Region::Composer)]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen { name: "steps-collapsed", hub: Some(steps_active), frame: STEPS, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "steps-expanded",
        hub: Some(steps_active),
        frame: STEPS,
        steps: &[Step::Select(FOCUS), Step::Click("steps-toggle"), Step::MoveAway],
    },
    Screen { name: "steps-done", hub: Some(steps_done), frame: STEPS, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "steps-with-queued",
        hub: Some(steps_with_queued),
        frame: STEPS_WITH_QUEUE,
        steps: &[Step::Select(FOCUS)],
    },
];

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn steps_active() -> TestHub {
    let hub = streaming();
    let chat = hub.last_session_id().unwrap();
    hub.say_todos(&chat, chats::steps_active());
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn steps_done() -> TestHub {
    let hub = conversation();
    let chat = hub.last_session_id().unwrap();
    hub.say_todos(&chat, chats::steps_done());
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn steps_with_queued() -> TestHub {
    let hub = queued();
    let chat = hub.last_session_id().unwrap();
    hub.say_todos(&chat, chats::steps_active());
    hub
}
