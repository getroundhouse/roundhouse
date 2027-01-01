use gpui_kit::px;
use test_hub::TestHub;

use super::super::screens::FOCUS;
use super::{Frame, Screen, Step};

pub(super) const STUDIO: Step = Step::OnAPairedHub("Mac Studio");
pub(super) const SELECT: Step = Step::Select(FOCUS);

pub(super) const OPEN: Step = Step::OpenSettings;
pub(super) const AGENTS: Step = Step::Click("settings-page-agents");
pub(super) const PREFS: Step = Step::Click("preferences");
pub(super) const SMALL: Step = Step::WindowWidth(px(840.0));
pub(super) const CODEX: Step = Step::Click("codex");

pub(super) const fn page(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}
