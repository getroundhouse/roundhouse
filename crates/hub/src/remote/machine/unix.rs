//! What this machine is called, for a pairing link, which a person reads on the phone.

use std::process::Command;

/// For people, such as "Ada's `MacBook` Pro". Blocks, since on a Mac it asks `scutil`.
pub(crate) fn this_machine_name() -> String {
    let host_name = host_name();
    let first_label = host_name.split('.').next().unwrap_or_default().to_string();
    scutil("ComputerName").unwrap_or(first_label)
}

/// One of the machine's names from `scutil --get`, on a Mac.
fn scutil(name: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let output = Command::new("scutil").args(["--get", name]).output().ok()?;
    let value = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !value.is_empty()).then_some(value)
}

fn host_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: gethostname writes at most the length it's given into the buffer, which outlives the call.
    let result = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if result != 0 {
        return String::new();
    }
    let end = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_has_a_name() {
        assert!(!this_machine_name().is_empty());
    }
}
