//! macOS plays it on a Force Touch trackpad, going by its accessibility settings, and a mouse feels nothing.

/// Plays what macOS plays when something dragged lines up with a guide, so a drag that settles on a place can be felt.
#[cfg(target_os = "macos")]
pub(crate) fn align() {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
        NSHapticFeedbackPerformer as _,
    };
    // At once, rather than at what AppKit takes for the next screen update, since GPUI draws through Metal on its own.
    // What was dragged moves in the frame being asked for, so the two still land together.
    NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
        NSHapticFeedbackPattern::Alignment,
        NSHapticFeedbackPerformanceTime::Now,
    );
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn align() {}
