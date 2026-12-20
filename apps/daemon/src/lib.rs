//! Hub entry point shared by the shipped program and the hub test harness.

mod config;
mod hub_role;
mod run;
mod service_builds;
mod service_log;

pub use config::Config;
pub use run::run;
