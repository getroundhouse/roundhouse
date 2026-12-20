//! Address hints for already paired devices. See docs/decisions/nearby-discovery.md.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
mod key;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod portable;
mod publication;

#[cfg(any(target_os = "macos", target_os = "ios"))]
use apple as backend;
pub use backend::browse;
pub use key::DiscoveryKey;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
use portable as backend;
pub use publication::{PairedKeys, publish};
