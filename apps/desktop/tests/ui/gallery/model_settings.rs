#![cfg(test)]
use std::sync::Arc;

use client_ui::model_selection::settings::Example;
use gpui_kit::{Context, IntoElement, PlatformTextSystem, Render, Window, px, size};
use spec_screens::{DESKTOP, report};

use super::headless;

pub(super) const CASES: [(&str, Example); 26] = [
    ("model-settings", Example::StartRow),
    ("model-settings-only-claude", Example::OnlyClaude),
    ("model-settings-no-agents", Example::NoAgents),
    ("model-settings-start", Example::StartRowMenu),
    ("model-settings-global", Example::GlobalMenu),
    ("model-settings-empty", Example::Empty),
    ("model-settings-unavailable-start", Example::UnavailableStart),
    ("model-settings-unavailable", Example::Unavailable),
    ("model-settings-row-menu", Example::ModelMenu),
    ("model-settings-level-menu", Example::Organize),
    ("model-settings-reordered", Example::Reordered),
    ("model-settings-saved", Example::Saved),
    ("model-settings-restore", Example::Restore),
    ("model-settings-seven", Example::Crowded),
    ("model-settings-one-choice", Example::Solo),
    ("model-settings-narrow", Example::Narrow),
    ("model-settings-narrow-level", Example::NarrowLevel),
    ("model-settings-insert", Example::Insert),
    ("model-settings-remove", Example::Remove),
    ("model-settings-add", Example::Add),
    ("model-settings-move", Example::Move),
    ("model-settings-no-match", Example::NoMatch),
    ("model-settings-narrow-speeds", Example::NarrowSpeeds),
    ("model-settings-speeds", Example::Speed),
    ("model-settings-fast", Example::SpeedFast),
    ("model-settings-faster", Example::FasterOnly),
];
struct Sheet(Example);
impl Render for Sheet {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.draw(w, cx)
    }
}

#[test]
fn model_settings_show_the_saved_order_and_the_destination_preview() {
    let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();
    for (name, example) in CASES {
        let mut cx = headless::app(&text);
        let width = if example.narrow() { 504.0 } else { 880.0 };
        let picture = headless::draw(&mut cx, size(px(width), px(832.0)), move |_| Sheet(example));
        problems.extend(DESKTOP.look_at(name, &picture));
    }
    report(&problems);
}
