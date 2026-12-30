//! Records a chat has many of aren't among every record, since some hold a lot, such as a subagent's report. They're
//! listed once a view asks for their chat, and kept until no view wants it.

#[cfg(test)]
mod tests;

mod held;
mod kinds;
pub(crate) use held::ByChat;
pub(crate) use kinds::OfChat;

mod named;
pub use named::subagent_named;
