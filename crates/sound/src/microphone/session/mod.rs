#[cfg(not(target_os = "ios"))]
mod elsewhere;
#[cfg(target_os = "ios")]
mod ios;

#[cfg(not(target_os = "ios"))]
pub(super) use elsewhere::Session;
#[cfg(target_os = "ios")]
pub(super) use ios::Session;
