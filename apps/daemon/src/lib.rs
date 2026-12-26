//! Hub entry point shared by the shipped program and the hub test harness.

mod config;
mod hub_role;
mod log_file;
mod run;
mod service_builds;

pub use config::Config;
pub use run::run;
