#[cfg(test)]
use protocol::client::ErrorCode;

#[cfg(test)]
use super::stand_in::{Answer, Script, StandIn};
#[cfg(test)]
use super::{ASK_WITHIN, GithubConfig};

#[cfg(test)]
mod tests;

mod approval;
pub use approval::{Approval, GithubRefreshToken, Granted};
mod code;
pub use code::DeviceCode;
#[cfg(test)]
use code::SCOPES;
mod pacing;
#[cfg(test)]
use pacing::{Asked, paced};
mod refusal;
use refusal::refusal;
mod renewal;
pub use renewal::Renewal;
