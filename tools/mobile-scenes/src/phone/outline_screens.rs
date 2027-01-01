use super::screens::{Hub, Screen, Step};
use super::worlds;

pub(super) const OUTLINE: &[Screen] = &[
    Screen {
        name: "outline-list",
        hub: Hub::Holds(worlds::long_chat),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::BrowseOutline { latest: false }],
    },
    Screen {
        name: "outline-latest",
        hub: Hub::Holds(worlds::long_chat),
        steps: &[Step::OpenChat(worlds::FOCUS_ROW), Step::BrowseOutline { latest: true }],
    },
];
