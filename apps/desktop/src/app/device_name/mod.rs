mod name;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(any(test, feature = "testing"))]
pub use name::the_device_name_is;
pub(crate) use name::{DeviceName, read_in_background};
#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;
