//! Stage the programs from a distribution plan, invoke Velopack and check the files it produced.

mod archive;
mod desktop;
mod linux;
mod mac;
mod packaging;
mod providers;
mod signing;
mod windows;

pub(crate) use linux::linux_archives;
pub(crate) use packaging::Package;

#[cfg(test)]
mod tests;
