//! Records a session has many of aren't among every record, since some hold a lot, such as a subagent's report. They're
//! listed once a view asks for their session, and kept until no view wants it.

#[cfg(test)]
mod tests;

mod held;
mod kinds;
pub(crate) use held::BySession;
pub(crate) use kinds::OfSession;

mod named;
pub use named::subagent_named;
