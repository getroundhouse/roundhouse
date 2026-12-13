//! Written before the provider is asked, so the hub knows which instances it made and can finish what a crash cut
//! short.

#[cfg(test)]
use super::Store;

#[cfg(test)]
mod tests;

mod base_image_rows;
mod instance_rows;
mod machines;
pub use base_image_rows::BaseImage;
pub(super) use instance_rows::record_instance;
pub use instance_rows::{InstanceStage, RecordedInstance};
