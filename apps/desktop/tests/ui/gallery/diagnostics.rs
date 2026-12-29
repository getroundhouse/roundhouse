//! Diagnostic lines and their evidence in a full and a narrow chat.

use std::sync::Arc;

use client_transcript::TitleExample;
use gpui_kit::{Context, IntoElement, PlatformTextSystem, Render, Window, px, size};

use self::Sheet::{Incident, Titles};
use super::headless;

#[derive(Clone, Copy)]
pub(super) enum Sheet {
    Incident(bool),
    Titles(TitleExample),
}

pub(super) const CASES: [(&str, f32, f32, Sheet); 15] = [
    ("diagnostics", 700.0, 160.0, Incident(false)),
    ("diagnostics-open", 700.0, 264.0, Incident(true)),
    ("diagnostics-narrow", 368.0, 380.0, Incident(true)),
    ("diagnostics-title-prompt", 700.0, 264.0, Titles(TitleExample::Initial)),
    ("diagnostics-title-prompt-narrow", 368.0, 320.0, Titles(TitleExample::Initial)),
    ("diagnostics-title-supplied", 700.0, 204.0, Titles(TitleExample::Supplied { workspace: true })),
    ("diagnostics-title-supplied-narrow", 368.0, 208.0, Titles(TitleExample::Supplied { workspace: false })),
    ("diagnostics-title-kept", 700.0, 96.0, Titles(TitleExample::Kept { open: false })),
    ("diagnostics-title-open", 700.0, 340.0, Titles(TitleExample::Kept { open: true })),
    ("diagnostics-title-narrow", 368.0, 392.0, Titles(TitleExample::Kept { open: true })),
    ("diagnostics-title-changed", 700.0, 476.0, Titles(TitleExample::Changed)),
    ("diagnostics-title-outcomes", 700.0, 344.0, Titles(TitleExample::Problems)),
    ("diagnostics-title-first", 368.0, 320.0, Titles(TitleExample::First)),
    ("diagnostics-title-long", 368.0, 532.0, Titles(TitleExample::Long)),
    ("diagnostics-title-skipped", 368.0, 344.0, Titles(TitleExample::Skipped)),
];

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match *self {
            Incident(open) => client_transcript::diagnostic_examples(open, window, cx),
            Titles(view) => client_transcript::title_diagnostic_examples(view, window, cx),
        }
    }
}

#[test]
fn the_chat_keeps_the_evidence_together_at_both_widths() {
    use spec_screens::{DESKTOP, report};
    let text: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut problems = Vec::new();
    for (name, width, height, sheet) in CASES {
        let mut cx = headless::app(&text);
        if matches!(sheet, Titles(_)) {
            cx.update(|cx| look::hold_still(0, cx));
        }
        let picture = headless::draw(&mut cx, size(px(width), px(height)), move |_| sheet);
        problems.extend(DESKTOP.look_at(name, &picture));
    }
    report(&problems);
}
