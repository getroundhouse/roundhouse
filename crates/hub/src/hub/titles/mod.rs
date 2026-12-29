//! A title is generated from what was typed and the images that came with it, since a prompt such as "how do we fix
//! this?" can be about a screenshot. Both a person and another chat can supply the first prompt. Each path that
//! saves one asks for a title after committing it, even when the prompt has to wait for setup or another turn.

#[cfg(test)]
use protocol::attachment::Attachment;
#[cfg(test)]
use protocol::model::{PromptLine, SessionId};

#[cfg(test)]
mod tests;

mod answers;
mod checking;
pub(super) use checking::Updates;
mod issues;
mod manual;
mod naming;
mod requests;
#[cfg(test)]
use naming::{MOST_IMAGE_BYTES, MOST_IMAGES, MOST_PROMPT_CHARS, WORK_SO_FAR, chosen_images, work_so_far};
