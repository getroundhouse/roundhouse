//! All of the daemon but `main`, so the tests run the same code from their own `main`,
//! `tools/stand-ins/daemon-for-tests`, which gives it another [`Config`].

mod config;
mod hub_role;
mod preflight;
mod run;
mod runtime;
mod service_builds;
mod service_log;
mod worker_reach;
mod worker_role;

pub use config::{Config, StopsWith, WorkerProtocol};
pub use run::run;
