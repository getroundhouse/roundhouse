use std::sync::Arc;

use gpui_kit::{AssetSource, HeadlessAppContext, PlatformTextSystem};
use look::Combination;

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
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(combination, cx));
    cx
}
