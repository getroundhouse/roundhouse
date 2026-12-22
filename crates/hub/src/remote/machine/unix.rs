//! The name used for pairing, project changes and workspace scripts.

use std::time::Duration;

use tokio::process::Command;

const NAME_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) async fn this_machine_name() -> String {
    if cfg!(target_os = "macos")
        && let Some(name) = computer_name(Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"])).await
    {
        return name;
    }
    host_name().split('.').next().unwrap_or_default().to_owned()
}

/// If the lookup stalls, dropping the timed-out future stops the child and lets setup and archive proceed.
async fn computer_name(command: &mut Command) -> Option<String> {
    let output = tokio::time::timeout(NAME_TIMEOUT, command.kill_on_drop(true).output()).await.ok()?.ok()?;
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

    #[tokio::test]
    async fn a_machine_has_a_name() {
        assert!(!this_machine_name().await.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_name_lookup_gives_way_to_the_hostname() {
        let (input, _keep_open) = std::io::pipe().unwrap();
        let start = tokio::time::Instant::now();
        assert_eq!(computer_name(Command::new("cat").stdin(input)).await, None);
        assert_eq!(start.elapsed(), NAME_TIMEOUT);
    }
}
