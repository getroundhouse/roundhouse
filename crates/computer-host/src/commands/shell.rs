#[cfg(unix)]
use std::path::Path;

use process::Environment;
use tokio::process::Command;

#[cfg(unix)]
const TEXT: &str = "ROUNDHOUSE_COMMAND";

/// A login shell, so a command finds what the person's profile puts on their `PATH`. Agents write for bash, so any
/// shell but bash or zsh hands the command to bash.
#[cfg(unix)]
pub(super) fn command(text: &str, machine: &Environment) -> Command {
    let shell = process::login_shell(machine.var("SHELL").as_deref());
    let mut command = Command::new(&shell);
    command.args(["-l", "-c"]);
    if runs_what_agents_write(&shell) {
        command.arg(text);
    } else {
        // Quoted so that bash expands the variable, since shells differ in how they would.
        command.arg(format!("exec bash -c 'eval \"${TEXT}\"'")).env(TEXT, text);
    }
    command
}

#[cfg(unix)]
fn runs_what_agents_write(shell: &Path) -> bool {
    shell.file_name().is_some_and(|name| name == "bash" || name == "zsh")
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
