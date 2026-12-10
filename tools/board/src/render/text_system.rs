use std::sync::Arc;

use gpui_kit::PlatformTextSystem;

use super::error::RenderError;

/// The Mac's, so text is set in San Francisco as the app sets it, and a board's picture is the app's.
#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of the other platforms', which have none to give")]
pub(super) fn text_system() -> Result<Arc<dyn PlatformTextSystem>, RenderError> {
    Ok(Arc::new(gpui_platform_apple::AppleTextSystem::new()))
}

/// None: elsewhere GPUI sets text in another font, so a picture of a board wouldn't be the app's.
#[cfg(not(target_os = "macos"))]
pub(super) fn text_system() -> Result<Arc<dyn PlatformTextSystem>, RenderError> {
    Err(RenderError::NotAMac)
}
