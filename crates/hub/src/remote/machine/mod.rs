#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::this_machine_name;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::this_machine_name;
