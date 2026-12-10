use std::sync::Arc;

use gpui_kit::{AssetSource, Global, HeadlessAppContext, PlatformTextSystem};
use look::Reach;

/// The reach [`app`] was given, which each window drawn in that app is given too.
pub(crate) struct DrawnFor(pub(crate) Reach);

impl Global for DrawnFor {}

/// The kit and the app's theme at `reach`, with `assets` for the icons. `text_system` finds the fonts and sets the
/// text, so two pictures match only when both were drawn with the same one.
pub fn app(reach: Reach, text_system: &Arc<dyn PlatformTextSystem>, assets: impl AssetSource) -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        look::apply(reach, cx);
        cx.set_global(DrawnFor(reach));
    });
    cx
}
