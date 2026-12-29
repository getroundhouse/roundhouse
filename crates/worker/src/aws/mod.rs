//! What AWS's tools are given in every process the worker starts while its project has a role: a config of the
//! worker's, which has them run the worker's hidden command for credentials. The worker gets those with a token from
//! the hub, and keeps them only in memory.

mod command;
mod credentials;
mod environment;
mod exchange;
mod files;
#[cfg(test)]
pub(crate) mod tests;

pub use command::print_aws_credentials;
pub use environment::AwsCredentialHelper;
pub(crate) use environment::AwsEnvironment;
pub(crate) use files::{CONFIG_FILE, CREDENTIALS_FILE, NO_MACHINE_ROLE, READS_CONFIG};
