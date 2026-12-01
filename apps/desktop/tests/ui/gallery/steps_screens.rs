#![cfg(test)]

use client_core::fake_hub::World;
use look::Region;
use spec_screens::chats;

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, queued, streaming};

const STEPS: Frame = Frame::Around(Part::Region(Region::Steps), &[Part::Region(Region::Composer)]);
const STEPS_WITH_QUEUE: Frame =
    Frame::Around(Part::Region(Region::Steps), &[Part::Region(Region::Queue), Part::Region(Region::Composer)]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "steps-collapsed",
        spec: "chats.md",
        world: Some(steps_active),
        frame: STEPS,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "steps-expanded",
        spec: "chats.md",
        world: Some(steps_active),
        frame: STEPS,
        steps: &[Step::Select(FOCUS), Step::Click("steps-toggle"), Step::MoveAway],
    },
    Screen {
        name: "steps-done",
        spec: "chats.md",
        world: Some(steps_done),
        frame: STEPS,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "steps-with-queued",
        spec: "chats.md",
        world: Some(steps_with_queued),
        frame: STEPS_WITH_QUEUE,
        steps: &[Step::Select(FOCUS)],
    },
];

fn steps_active() -> World {
    let mut world = streaming();
    let chat = world.sessions.last().unwrap().id.clone();
    world.say_todos(&chat, chats::steps_active());
    world
}

fn steps_done() -> World {
    let mut world = conversation();
    let chat = world.sessions.last().unwrap().id.clone();
    world.say_todos(&chat, chats::steps_done());
    world
}

fn steps_with_queued() -> World {
    let mut world = queued();
    let chat = world.sessions.last().unwrap().id.clone();
    world.say_todos(&chat, chats::steps_active());
    world
}
