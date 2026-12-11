use std::sync::Arc;

use gpui_kit::PlatformTextSystem;

use super::error::RenderError;

/// The Mac's, so text is set in San Francisco as the app sets it, and a board's picture is the app's. Cached across
/// renders in the same process so CoreText font lookups stay warm.
#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of the other platforms', which have none to give")]
pub(super) fn text_system() -> Result<Arc<dyn PlatformTextSystem>, RenderError> {
    static SYSTEM: std::sync::OnceLock<Arc<dyn PlatformTextSystem>> = std::sync::OnceLock::new();
    Ok(Arc::clone(SYSTEM.get_or_init(|| Arc::new(gpui_platform_apple::AppleTextSystem::new()))))
}

/// None: elsewhere GPUI sets text in another font, so a picture of a board wouldn't be the app's.
#[cfg(not(target_os = "macos"))]
pub(super) fn text_system() -> Result<Arc<dyn PlatformTextSystem>, RenderError> {
    Err(RenderError::NotAMac)
}
