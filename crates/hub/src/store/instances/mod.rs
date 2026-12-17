//! Written before the provider is asked, so the hub knows which instances it made and can finish what a crash cut
//! short.

#[cfg(test)]
use super::Store;

#[cfg(test)]
mod tests;

mod base_image_rows;
mod instance_rows;
mod machines;
mod worker_scope;
pub use base_image_rows::BaseImage;
pub(crate) use instance_rows::WorkerAdmission;
pub(super) use instance_rows::record_instance;
pub use instance_rows::{InstanceStage, RecordedInstance};
pub(crate) use worker_scope::WorkerScope;
