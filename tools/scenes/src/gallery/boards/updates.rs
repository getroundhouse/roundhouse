use desktop::updates::Channel;

use super::common::{OPEN, SELECT, page};
use super::{Screen, Step, worlds};

const APP: Step = Step::Click("settings-page-updates");
const STABLE: Step = Step::UpdateChannel(Channel::Stable, false);

pub(super) const EXAMPLES: &[Screen] = &[
    page(
        "channel-menu",
        worlds::conversation,
        &[
            SELECT,
            OPEN,
            APP,
            Step::UpToDate,
            STABLE,
            Step::Click("release-channel"),
            Step::PointItem("Edge, Every change as it ships"),
        ],
    ),
    page(
        "ahead-of-stable",
        worlds::conversation,
        &[SELECT, OPEN, APP, Step::UpToDate, Step::UpdateChannel(Channel::Stable, true)],
    ),
    page("settings-update-ready", worlds::conversation, &[SELECT, OPEN, APP, Step::UpdateReady("1.0.1"), STABLE]),
    page("app-version-link", worlds::conversation, &[SELECT, Step::Point("version")]),
];
