#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod app;
mod assets;
mod background;
mod chat;
mod chrome;
mod diagnostics;
mod dictating;
mod hub_link;
mod network;
mod paired_hubs;
mod private;
mod recordings;
mod safe_area;
mod settings;
mod vault;

#[cfg(feature = "testing")]
pub use app::open_window_connecting;
pub use app::{DICTATION, KEEP_RECORDINGS, LANGUAGE, MobileApp, PAUSE_MEDIA, Startup, open_window};
pub use assets::Assets;
#[cfg(all(feature = "testing", not(target_os = "ios")))]
pub use chat::supply_photos;
pub use chat::{HIDE, MICROPHONE, OPEN_SETTINGS, PhotoSource, TURN_ON};
#[cfg(target_os = "ios")]
pub use diagnostics::start as start_telemetry;
pub use dictating::{DOWNLOAD_ON_MOBILE_DATA, start as start_dictation};
#[cfg(feature = "testing")]
pub use dictating::{is_waiting, readiness, use_model};
pub use dictation_ui::inputs::INPUT;
#[cfg(feature = "testing")]
pub use dictation_ui::inputs::{microphone_lists, show_microphones};
#[cfg(any(test, feature = "testing"))]
pub use hub_link::the_retry_waits_are;
#[cfg(target_os = "ios")]
pub use network::this_phones;
pub use network::{Network, Told};
pub use paired_hubs::PairedHubs;
#[cfg(feature = "testing")]
pub use safe_area::the_safe_area_is;
pub use settings::Settings;
#[cfg(any(target_os = "ios", test))]
pub use vault::DeviceVault;
#[cfg(any(test, feature = "testing"))]
pub use vault::MemoryVault;
pub use vault::{Vault, VaultError};
