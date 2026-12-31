use super::screens::{Hub, Screen, Step};
use super::worlds;

pub(super) const CONNECTIONS: &[Screen] = &[
    Screen { name: "connecting", hub: Hub::NeverAnswers, steps: &[] },
    Screen { name: "hub-updating-at-first", hub: Hub::Updating(0), steps: &[] },
    Screen { name: "hub-updating", hub: Hub::Updating(43), steps: &[] },
    Screen { name: "hub-updating-open", hub: Hub::Holds(worlds::hub), steps: &[Step::UpdateTheHub(43)] },
    Screen { name: "unreachable", hub: Hub::Unreachable, steps: &[] },
    Screen { name: "hub-older", hub: Hub::Older, steps: &[Step::Tap("hub")] },
    Screen { name: "hub-lost", hub: Hub::Holds(worlds::hub), steps: &[Step::LoseTheHub] },
];
