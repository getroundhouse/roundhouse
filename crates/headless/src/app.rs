use std::sync::Arc;

use gpui_kit::component::Theme;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::{App, AssetSource, HeadlessAppContext, PlatformTextSystem};
use look::Combination;

/// The headless platform reports that scrollbars are always visible. Pictures use hover scrollbars.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::set_scrollbar_mode(ScrollbarMode::Hover, cx);
}

/// The kit and the app's theme for `combination`, which each window drawn in the app is given, with `assets` for the
/// icons. `text_system` finds the fonts and sets the text, so two pictures match only when both were drawn with the
/// same one.
pub fn app(
    combination: Combination,
    text_system: &Arc<dyn PlatformTextSystem>,
    assets: impl AssetSource,
) -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(init);
    cx.update(|cx| look::apply(combination, cx));
    cx
}
