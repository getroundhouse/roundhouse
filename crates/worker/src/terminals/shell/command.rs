use std::ffi::{OsStr, OsString};

use process::{Environment, TakesEnvironment};

/// Every system knows it, unlike Ghostty's own name, which needs Ghostty's terminfo installed, and Ghostty's
/// terminal core does what it describes.
const TERM: &str = "xterm-256color";
/// Says the terminal takes any colour, which `TERM` can't, so a program that checks, such as an editor's theme, uses
/// its own colours rather than the nearest of 256.
const COLORTERM: &str = "truecolor";
/// What another terminal app sets for its programs, which a hub started from one passes on, and which would tell a
/// program here that it runs in that app, as `TMUX` stops tmux starting.
const OTHER_TERMINALS_ENV: &[&str] = &[
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TERM_SESSION_ID",
    "TERMINFO",
    "TERMINAL_EMULATOR",
    "COLORFGBG",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "TMUX",
    "TMUX_PANE",
    "STY",
    "WINDOW",
    "WINDOWID",
    "VTE_VERSION",
    "KONSOLE_VERSION",
    "WT_SESSION",
    "WT_PROFILE_ID",
];
const OTHER_TERMINALS_PREFIXES: &[&str] = &["GHOSTTY_", "KITTY_", "ITERM_", "WEZTERM_", "ALACRITTY_", "KONSOLE_DBUS_"];

/// Gives `command` what the shell's environment changes from the worker's: the hub's variables, less those other
/// terminal apps set, then `TERM` and `COLORTERM`, and then what the worker was given.
pub(super) fn environment(command: &mut impl TakesEnvironment, env: &[(String, String)], given: &Environment) {
    let inherited = std::env::vars_os().map(|(name, _)| name);
    let names: Vec<OsString> = inherited.chain(env.iter().map(|(name, _)| name.into())).collect();
    for (name, value) in env {
        command.give(OsStr::new(name), OsStr::new(value));
    }
    for name in names.iter().filter(|name| another_terminals(name)) {
        command.take_out(name);
    }
    command.give(OsStr::new("TERM"), OsStr::new(TERM));
    command.give(OsStr::new("COLORTERM"), OsStr::new(COLORTERM));
    given.apply(command);
}

fn another_terminals(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    OTHER_TERMINALS_ENV.iter().any(|other| name == other.as_bytes())
        || OTHER_TERMINALS_PREFIXES.iter().any(|prefix| name.starts_with(prefix.as_bytes()))
}
