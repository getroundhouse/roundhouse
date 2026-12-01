#![cfg(test)]

use std::fmt;
use std::path::PathBuf;

use super::{Stack, wait_until};

/// Put in a script as its path for the fake agent's `slow-until:` and the like, whose work ends once it's opened.
pub(crate) struct Gate(PathBuf);

impl Gate {
    /// A gate at `name` in the test's directory, so each of a test's gates needs a name of its own.
    pub(crate) fn new(stack: &Stack, name: &str) -> Self {
        Self(stack.dir.path().join(name))
    }

    pub(crate) fn open(&self) {
        std::fs::write(&self.0, "").unwrap();
    }

    /// Opens the gate once the fake agent has the prompt, so the prompt is taken into the turn however soon the work
    /// ends. Recorded isn't enough, since the hub sends it on after.
    pub(crate) fn open_once_the_agent_has_a_prompt(&self) {
        let prompted = PathBuf::from(format!("{}.prompted", self.0.display()));
        wait_until("the agent to have the prompt", || prompted.exists());
        self.open();
    }

    /// The fake agent counts them beside the gate, so a test waits for it to have said more rather than for a time.
    pub(crate) fn said(&self) -> usize {
        std::fs::read_to_string(format!("{}.said", self.0.display())).map_or(0, |said| said.lines().count())
    }
}

impl fmt::Display for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}
