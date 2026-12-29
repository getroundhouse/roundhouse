//! What an agent asks as it gives a project an AWS role, and whose AWS login Local uses.

mod agent;
mod approval;
mod local;
mod parts;
mod window;

pub use agent::{AwsAgent, aws_agent};
pub use approval::{AwsRequest, aws_approval};
pub use window::{AwsOnLocal, aws_on_local};
