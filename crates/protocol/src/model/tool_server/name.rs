use std::fmt;

use serde::{Deserialize, Serialize};

use crate::capability::setup::ServerName;
use crate::worker::{BROWSER_SERVER, COMPUTER_SERVER, TOOLS_SERVER};

/// Whatever the person likes, such as `Linear (Northwind)`. Agents call it [`ToolServerName::for_agents`].
///
/// Only [`ToolServerName::typed`] checks one. One that's read is as the hub that kept it took it, by its own build's
/// rule, so a change to the rule leaves every record readable.
#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct ToolServerName(String);

#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolServerNameError {
    #[error("an MCP server needs a name")]
    Empty,
    #[error("an MCP server's name is at most {most} characters")]
    TooLong { most: usize },
    #[error("an MCP server's name can't have a line break or another control character in it")]
    ControlCharacter,
    #[error("agents have Roundhouse's own tools under that name, so the MCP server needs another")]
    RoundhousesOwn,
}

/// The longest name agents call a server by, which leaves room beside it for a tool's name, since a CLI makes each
/// tool's name from both.
const MOST_FOR_AGENTS: usize = 32;

/// What agents call a server whose name has nothing they can take, such as one in Japanese.
const NOTHING_TO_TAKE: &str = "server";

/// The names agents have the worker's servers under, which none of the hub's is given.
const THE_WORKERS: [&str; 3] = [TOOLS_SERVER, BROWSER_SERVER, COMPUTER_SERVER];

/// Added to what agents would call one of the hub's servers that a hub stored before its name was one of
/// [`THE_WORKERS`], so it's still given to agents beside the worker's. *Unconfirmed.*
const BESIDE_THE_WORKERS: &str = "_mcp";

impl ToolServerName {
    /// Room for what a server is and whose account it's for. Past this it's more likely a paste by mistake.
    pub const MOST_CHARS: usize = 64;

    pub fn typed(text: &str) -> Result<Self, ToolServerNameError> {
        let name = text.trim();
        if name.is_empty() {
            return Err(ToolServerNameError::Empty);
        }
        if name.chars().any(char::is_control) {
            return Err(ToolServerNameError::ControlCharacter);
        }
        if name.chars().count() > Self::MOST_CHARS {
            return Err(ToolServerNameError::TooLong { most: Self::MOST_CHARS });
        }
        let name = Self(name.to_owned());
        if is_the_workers(&name.taken()) {
            return Err(ToolServerNameError::RoundhousesOwn);
        }
        Ok(name)
    }

    pub fn stored(text: String) -> Self {
        Self(text)
    }

    /// Such as `Linear_Northwind` for `Linear (Northwind)`. A CLI makes a tool's name from its server's, `__` between
    /// them, so a name with no `__` can't be the start of another server's tool's, and each CLI takes every character
    /// in it. It's stored nowhere, so a renamed server has its new one from each agent's next start. It's never one of
    /// the worker's servers' names, which [`ToolServerName::typed`] refuses, but which a hub can have stored.
    pub fn for_agents(&self) -> ServerName {
        let taken = self.taken();
        if is_the_workers(&taken) { format!("{taken}{BESIDE_THE_WORKERS}").into() } else { taken.into() }
    }

    fn ascii_name(&self) -> String {
        let mut taken = String::with_capacity(self.0.len());
        for c in self.0.chars() {
            if c.is_ascii_alphanumeric() || c == '-' {
                taken.push(c);
            } else if !taken.ends_with('_') {
                taken.push('_');
            }
        }
        taken
    }

    /// The cut happens after replacing punctuation, so counting the characters typed can mislead.
    pub fn shortened_at(&self) -> Option<usize> {
        (self.ascii_name().trim_matches(['_', '-']).len() > MOST_FOR_AGENTS).then_some(MOST_FOR_AGENTS)
    }

    fn taken(&self) -> String {
        let at_an_end = ['_', '-'];
        let ascii = self.ascii_name();
        let taken = ascii.trim_matches(at_an_end);
        // All ASCII, so any byte is the end of a character.
        let taken = taken[..taken.len().min(MOST_FOR_AGENTS)].trim_end_matches(at_an_end);
        if taken.is_empty() { NOTHING_TO_TAKE } else { taken }.to_owned()
    }

    pub fn is_same_for_agents(&self, other: &ToolServerName) -> bool {
        self.for_agents().as_str().eq_ignore_ascii_case(other.for_agents().as_str())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_the_workers(taken: &str) -> bool {
    THE_WORKERS.iter().any(|workers| taken.eq_ignore_ascii_case(workers))
}

impl fmt::Display for ToolServerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
