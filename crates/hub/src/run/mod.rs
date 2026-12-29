#[cfg(test)]
use std::sync::Arc;

mod metrics;
mod opening;
mod public_entrance;
mod shutdown;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod updating;

mod startup;
pub use metrics::ProcessMetrics;
#[cfg(test)]
use opening::recover;
#[cfg(test)]
use shutdown::let_go;
#[cfg(test)]
use startup::HubLock;
pub use startup::{Ended, HubConfig, run};
