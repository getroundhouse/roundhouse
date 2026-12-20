//! A request to use a tool is asked as a question the agent never asked: to allow the use or deny it, with a row to
//! type what the agent should do instead, which denies it in those words.

#[cfg(test)]
mod tests;

mod choices;
pub(super) use choices::INSTEAD;
#[cfg(test)]
use choices::Shown;
pub(crate) use choices::ToolUse;
