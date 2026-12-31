//! The same draft with space beside the composer and with controls at the window edge.

use gpui_kit::px;

use super::common::{SELECT, page};
use super::{Screen, Step, worlds};

const HIDE_LEFT: Step = Step::Click("toggle-sidebar");
const HIDE_RIGHT: Step = Step::Click("toggle-diff");
const DRAFT: Step = Step::Type(
    "Keep the badge visible when the workspace name is long. Can you show me how it looks with the sidebar at its narrowest and a pull request still in draft?",
);

pub(super) const EXAMPLES: &[Screen] = &[
    page("notice-workspaces", worlds::streaming, &[SELECT, Step::MoveAway, DRAFT]),
    page(
        "notice-wide",
        worlds::streaming,
        &[SELECT, Step::MoveAway, HIDE_LEFT, HIDE_RIGHT, Step::WindowWidth(px(1664.0)), DRAFT],
    ),
    page(
        "notice-narrow",
        worlds::streaming,
        &[SELECT, Step::MoveAway, HIDE_LEFT, HIDE_RIGHT, Step::WindowWidth(px(928.0)), DRAFT],
    ),
];
