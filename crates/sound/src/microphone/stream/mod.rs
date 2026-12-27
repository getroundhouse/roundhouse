#[cfg(not(target_os = "ios"))]
mod elsewhere;
#[cfg(target_os = "ios")]
mod hardware;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(any(target_os = "ios", test))]
mod processing;
#[cfg(any(target_os = "ios", test))]
mod route;
#[cfg(target_os = "ios")]
mod unit;

#[cfg(not(target_os = "ios"))]
pub(super) use elsewhere::Stream;
#[cfg(target_os = "ios")]
pub(super) use ios::Stream;
