#[cfg(unix)]
mod installer;
#[cfg(target_os = "macos")]
mod on_a_mac;
#[cfg(target_os = "linux")]
mod on_linux;
mod script;
