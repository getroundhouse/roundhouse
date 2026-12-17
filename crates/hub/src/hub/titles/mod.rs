//! A title is generated from what was typed and the images that came with it, since a prompt such as "how do we fix
//! this?" can be about a screenshot.

#[cfg(test)]
use protocol::attachment::Attachment;
#[cfg(test)]
use protocol::model::{PromptLine, SessionId};

#[cfg(test)]
mod tests;

mod manual;
mod naming;
#[cfg(test)]
use naming::{MOST_IMAGE_BYTES, MOST_IMAGES, MOST_PROMPT_CHARS, WORK_SO_FAR, chosen_images, work_so_far};
