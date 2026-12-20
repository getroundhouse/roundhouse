//! The same report with the evidence folded and open, in a full and a narrow chat.

use std::sync::Arc;

use gpui_kit::{Context, IntoElement, PlatformTextSystem, Render, Window, px, size};
use spec_screens::Picture;

use super::headless;

struct Sheet(bool);

pub(super) const CASES: [(&str, f32, f32, bool); 3] = [
    ("diagnostics", 700.0, 160.0, false),
    ("diagnostics-open", 700.0, 264.0, true),
    ("diagnostics-narrow", 368.0, 380.0, true),
];

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        client_transcript::diagnostic_examples(self.0, window, cx)
    }
}

fn draw(text: &Arc<dyn PlatformTextSystem>, width: f32, height: f32, open: bool) -> Picture {
    let mut cx = headless::app(text);
    headless::draw(&mut cx, size(px(width), px(height)), move |_| Sheet(open))
}

#[test]
fn the_chat_keeps_the_evidence_together_at_both_widths() {
    use spec_screens::{DESKTOP, report};
    let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();
    for (name, width, height, open) in CASES {
        let picture = draw(&text, width, height, open);
        problems.extend(DESKTOP.look_at(name, &picture));
    }
    report(&problems);
}
