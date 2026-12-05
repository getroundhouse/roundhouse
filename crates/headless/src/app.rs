use std::sync::Arc;

use gpui_kit::{AssetSource, HeadlessAppContext, PlatformTextSystem};

/// The kit and the app's theme, with `assets` for the icons. `text_system` finds the fonts and sets the text, so two
/// pictures match only when both were drawn with the same one.
pub fn app(text_system: &Arc<dyn PlatformTextSystem>, assets: impl AssetSource) -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(look::apply);
    cx
}
