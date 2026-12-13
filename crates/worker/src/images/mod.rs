//! Text an agent writes is untrusted, so only an image or video the transcript can show, inside the worktree once every
//! link is followed, can be read.

#[cfg(test)]
mod tests;

mod reading;

pub(crate) use reading::attachment;
#[cfg(test)]
use reading::read;
