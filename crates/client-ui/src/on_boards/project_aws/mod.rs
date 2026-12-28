//! How a project gets an AWS role, and whose AWS login Local uses.

mod approval;
mod local;
mod page;
mod parts;
mod window;

pub use approval::{AwsRequest, aws_approval};
pub use page::{RoleState, Service};
pub use window::{AwsPage, AwsWindow, aws_window};
