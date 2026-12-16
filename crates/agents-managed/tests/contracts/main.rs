#![cfg(test)]

// The scripted CLIs run under sandbox-exec.
#[cfg(target_os = "macos")]
mod scripted;
