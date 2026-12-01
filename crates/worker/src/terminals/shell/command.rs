use std::ffi::OsStr;

use portable_pty::CommandBuilder;
use process::{Environment, TakesEnvironment};

/// Every system knows it, unlike Ghostty's own name, which needs a description of its own installed, and Ghostty's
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

/// The user's login shell, so it reads their profile. On Windows it's `cmd.exe`, or whatever `ComSpec` names.
pub(super) fn shell(cwd: &str, env: Vec<(String, String)>, given: &Environment) -> CommandBuilder {
    let mut command = CommandBuilder::new_default_prog();
    command.cwd(cwd);
    for (name, value) in env {
        command.env(name, value);
    }
    let others: Vec<String> = command.iter_full_env_as_str().map(|(name, _)| name.to_string()).collect();
    for name in others.into_iter().filter(|name| another_terminals(name)) {
        command.env_remove(name);
    }
    command.env("TERM", TERM);
    command.env("COLORTERM", COLORTERM);
    given.apply(&mut Shell(&mut command));
    command
}

/// Wrapped, since neither the trait nor portable-pty's command is this crate's.
struct Shell<'a>(&'a mut CommandBuilder);

impl TakesEnvironment for Shell<'_> {
    fn take_out(&mut self, name: &OsStr) {
        self.0.env_remove(name);
    }

    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.0.env(name, value);
    }

    /// What it inherits is what portable-pty copied of this process's environment as the command was made, and what
    /// it was told is what was set on it since. Portable-pty lists each only by names that are UTF-8.
    fn inherit_nothing(&mut self) {
        let told: Vec<&str> = self.0.iter_extra_env_as_str().map(|(name, _)| name).collect();
        let full = self.0.iter_full_env_as_str().map(|(name, _)| name);
        let inherited: Vec<String> = full.filter(|name| !told.contains(name)).map(str::to_string).collect();
        for name in inherited {
            self.0.env_remove(name);
        }
    }
}

fn another_terminals(name: &str) -> bool {
    OTHER_TERMINALS_ENV.contains(&name) || OTHER_TERMINALS_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}
