use super::screens::{Hub, Screen, Step};
use super::{goal_worlds, worlds};

const MENU: &[Step] = &[Step::OpenChat(worlds::FOCUS_ROW), Step::Tap("composer-menu"), Step::WaitFor("popup-menu")];

pub(super) const PHOTOS: &[Screen] = &[
    Screen { name: "chat-photos", hub: Hub::Holds(worlds::hub), steps: MENU },
    Screen { name: "chat-photos-without-plan", hub: Hub::Holds(goal_worlds::working_on_one), steps: MENU },
    Screen {
        name: "chat-paste",
        hub: Hub::Holds(worlds::hub),
        steps: &[
            Step::OpenChat(worlds::FOCUS_ROW),
            Step::PasteScreenshot { caption: "How can we make this easier to read?" },
        ],
    },
];
