//! How a project gets an AWS role, the hub's public address, and whose AWS login Local uses.

mod approval;
mod local;
mod page;
mod parts;
mod services;
mod window;

pub use approval::{AwsRequest, aws_approval};
pub use page::{RoleState, Service};
pub use services::AddressState;
pub use window::{AwsPage, AwsWindow, aws_window};
