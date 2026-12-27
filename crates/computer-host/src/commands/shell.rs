use process::Environment;
use tokio::process::Command;

/// A login shell, so a command finds what the person's profile puts on their `PATH`.
#[cfg(unix)]
pub(super) fn command(text: &str, machine: &Environment) -> Command {
    let mut command = Command::new(process::login_shell(machine.var("SHELL").as_deref()));
    command.args(["-l", "-c", text]);
    command
}

/// PowerShell, given the text encoded, since how it would read the quotes in an argument depends on what they hold.
#[cfg(windows)]
pub(super) fn command(text: &str, _machine: &Environment) -> Command {
    use base64::Engine as _;

    let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(encoded);
    let mut command = Command::new("powershell.exe");
    command.args(["-NoLogo", "-NonInteractive", "-EncodedCommand", &encoded]);
    command
}
