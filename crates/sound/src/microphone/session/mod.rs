#[cfg(not(target_os = "ios"))]
mod elsewhere;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(any(target_os = "ios", test))]
mod route;

#[cfg(not(target_os = "ios"))]
pub(super) use elsewhere::{Session, name};
#[cfg(target_os = "ios")]
pub(super) use ios::{Session, name};
