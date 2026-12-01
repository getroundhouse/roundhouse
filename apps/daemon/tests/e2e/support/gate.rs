//! The UI tests have a `Gate` of their own, until #248 gives the two suites one support.

#![cfg(test)]

use std::fmt;
use std::path::PathBuf;

use super::{Stack, wait_until};

/// The fake agent's `*-until:` commands, and [`Gate::shell_wait`], work until it's opened.
pub(crate) struct Gate(PathBuf);

impl Gate {
    /// Each of a test's gates needs a name of its own.
    pub(crate) fn new(stack: &Stack, name: &str) -> Self {
        Self(stack.path(name))
    }

    pub(crate) fn open(&self) {
        std::fs::write(&self.0, "").unwrap();
    }

    /// Gives up once the stack's directory has gone too, so a test that fails before opening it leaves nothing waiting.
    pub(crate) fn shell_wait(&self) -> String {
        let dir = self.0.parent().map_or_default(|dir| dir.display().to_string());
        format!("until [ -e '{}' ] || [ ! -d '{dir}' ]; do sleep 0.05; done", self.0.display())
    }

    /// A prompt the hub has recorded isn't enough, since the hub sends it on to the agent after.
    pub(crate) fn wait_for_a_prompt(&self) {
        let prompted = PathBuf::from(format!("{}.prompted", self.0.display()));
        wait_until("the agent to have the prompt", || prompted.exists());
    }

    pub(crate) fn open_once_the_agent_has_a_prompt(&self) {
        self.wait_for_a_prompt();
        self.open();
    }

    pub(crate) fn said(&self) -> usize {
        std::fs::read_to_string(format!("{}.said", self.0.display())).map_or(0, |said| said.lines().count())
    }
}

impl fmt::Display for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}
