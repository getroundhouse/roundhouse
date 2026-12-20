//! What a prompt has to be to go, sent or queued, so the hub and every client refuse the same ones and say the same
//! about them.

mod from;
mod says;
mod selection;

pub use from::PromptFrom;
pub use says::{Prompt, PromptProblem, says_or_carries};
pub use selection::{ComposerSelection, ModelSelection, SelectionOrigin};
