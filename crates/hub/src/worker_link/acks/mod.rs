//! A worker keeps everything numbered until a hub says it's recorded, for the next hub. The hub says so as it goes,
//! since each session's record holds only its own last number, and no one number covers every session. *Unconfirmed.*

#[cfg(test)]
mod tests;

mod telling;

pub(crate) use telling::Acks;
pub(super) use telling::acknowledge;
