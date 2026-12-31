//! How a command introduces itself to the hub, and what it says while the hub can't answer it yet.

use std::io::{IsTerminal as _, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};

use client_core::{ControlConnection, Introduction};
use protocol::client::startup::Startup;

/// Says how a hub's update is going to a person at a terminal, and to nothing that reads what a command prints.
pub(crate) fn cli() -> Introduction {
    let introduction = Introduction { control: ControlConnection::Omit, .."cli".into() };
    if !std::io::stderr().is_terminal() {
        return introduction;
    }
    let line = Line::default();
    introduction.hearing_start(move |step| line.hears(step))
}

/// A line of the terminal, written over as the update gets further. It's cleared once the wait is over, however it
/// ended, so what the command prints takes its place.
#[derive(Default)]
struct Line {
    written: AtomicBool,
}

impl Line {
    fn hears(&self, step: &Startup) {
        if let Some(words) = words(step) {
            self.written.store(true, Ordering::Relaxed);
            write(&format!("\r{words}"));
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if self.written.load(Ordering::Relaxed) {
            write("\r\x1b[K");
        }
    }
}

/// The command goes on whether or not anyone can read this.
fn write(text: &str) {
    let mut stderr = std::io::stderr();
    let _ = stderr.write_all(text.as_bytes()).and_then(|()| stderr.flush());
}

fn words(step: &Startup) -> Option<String> {
    match step {
        // Some steps can take minutes and can't say how far they've got.
        Startup::UpdatingDatabase { percent: 0 } => Some("Updating hub…".to_owned()),
        Startup::UpdatingDatabase { percent } => Some(format!("Updating hub… {percent}%")),
        Startup::Starting | Startup::Ready | Startup::Failed(_) | Startup::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_update_says_anything_while_a_command_waits() {
        assert_eq!(words(&Startup::UpdatingDatabase { percent: 0 }).as_deref(), Some("Updating hub…"));
        assert_eq!(words(&Startup::UpdatingDatabase { percent: 43 }).as_deref(), Some("Updating hub… 43%"));
        assert_eq!(words(&Startup::Starting), None);
        assert_eq!(words(&Startup::Ready), None);
    }
}
