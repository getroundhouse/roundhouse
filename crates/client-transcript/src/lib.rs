//! `docs/decisions/transcript-on-gpui-kit.md` has why it's built on the kit's Markdown blocks. The data is in
//! `client_core::transcript_log`, which knows nothing about rendering.

#![warn(clippy::wildcard_enum_match_arm)]

mod attachments;
mod diagnostics;
mod diagrams;
mod document;
mod file_links;
mod find;
#[cfg(test)]
mod fixtures;
mod folds;
mod images_that_open;
mod item_key;
mod linked_images;
mod list;
mod log_block;
mod model_names;
pub mod on_boards;
mod proposal;
mod questions;
mod read_aloud;
mod references;
mod restore;
mod reveal;
mod rows;
mod scroll_area;
mod selection;
mod server_card;
mod step_keys;
mod stops;
mod task_lines;
mod texts;
mod transcript;
mod videos;

pub use ::transcript::calls::agent::shown_kind;
#[cfg(any(feature = "testing", test))]
pub use diagnostics::{TitleExample, diagnostic_examples, title_diagnostic_examples};
pub use diagrams::{StillDiagram, still_diagram};
pub use document::{ChangedBlock, Document, added_block, removed_block};
pub use file_links::{FileLink, FileLinks, FileTarget};
pub use list::{Place, TranscriptList};
pub use proposal::{ICON as PROPOSAL_ICON, ProposalEvent, ProposalView};
pub use questions::{QuestionCard, QuestionEdit, QuestionPages, QuestionPanel};
pub use read_aloud::{ReadAloud, TurnToRead};
pub use restore::restore_panel;
pub use rows::compaction::ICON as COMPACTION_ICON;
pub use rows::{
    ABOVE_THE_COMPOSER, COMPOSER_WIDTH, CallLine, EditPreview, FollowLine, Incoming, RetryContext, RetryControls,
    agent_change, around_column, call_line, edit_preview, follow_line, fresh_context, in_column, incoming, open_button,
    retry_controls, subagent_standing,
};
pub use selection::{KEY_CONTEXT, Way};
#[cfg(feature = "testing")]
pub use server_card::examples::report_request;
pub use step_keys::{SelectStepBack, SelectStepOn, StepBack, StepOn, Steps};
pub use transcript::{
    Headings, OutlineClick, OutlineFeedback, SetupAction, Transcript, TranscriptEvent, chat_disconnected,
};
pub use videos::{Still, VideoPlayer, VideoSource, still};

/// Such as its workspace, whose words the field favours after its own hint words.
type DictationHints = Box<dyn for<'a> Fn(&'a gpui_kit::App) -> client_core::hints::Around<'a>>;

#[cfg(any(test, feature = "testing"))]
pub const QUESTION_SETTLES: std::time::Duration = questions::SETTLE;
