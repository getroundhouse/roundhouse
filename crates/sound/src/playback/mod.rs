#[cfg(not(target_os = "macos"))]
mod elsewhere;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(target_os = "macos", test))]
mod rate;

#[cfg(not(target_os = "macos"))]
pub(crate) use elsewhere::wait;
#[cfg(target_os = "macos")]
pub(crate) use mac::wait;
