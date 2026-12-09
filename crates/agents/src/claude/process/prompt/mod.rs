//! Files come before what was typed, which is where Anthropic's guidance puts images. `docs/reference/claude-cli.md`
//! has what was checked.

#[cfg(test)]
use protocol::attachment::{AttachmentFile, MediaType};
#[cfg(test)]
use protocol::prompt::Prompt;
#[cfg(test)]
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

mod message;
pub(super) use message::user_message;
pub(in crate::claude) use message::{image_block, user_line_saying};

#[cfg(test)]
use crate::attachments::INLINE_IMAGE_BYTES;
