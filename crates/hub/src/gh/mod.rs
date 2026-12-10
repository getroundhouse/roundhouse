//! Nothing else in the hub knows `gh`'s flags or what it prints.

mod reading;
mod running;
#[cfg(test)]
#[cfg(unix)]
mod tests;
mod token;

#[cfg_attr(
    not(any(test, feature = "testing")),
    expect(unreachable_pub, reason = "re-exported under the testing feature")
)]
pub use reading::GhRead;
#[cfg(any(test, feature = "testing"))]
pub use reading::GhStandIn;
pub(crate) use reading::{Gh, GhTokens};
