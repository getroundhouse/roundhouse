//! Nothing else in the hub runs `ssh`, or knows what it prints.

mod reading;
#[cfg(test)]
#[cfg(unix)]
mod tests;

pub use reading::Ssh;
pub(crate) use reading::SshProgram;
