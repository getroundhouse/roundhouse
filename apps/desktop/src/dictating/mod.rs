//! What the app holds of dictation: the person's choice, and how it stands as it follows that choice.

mod deleting;
pub(crate) mod elsewhere;
pub(crate) mod keeping;
mod microphone;
mod readiness;
mod source;
mod words;

pub(crate) use client_ui::dictation_model::{observe, observe_in, observe_progress, retry};
pub use client_ui::dictation_status::{DELETE, RETRY, STATUS};
#[cfg(any(test, feature = "testing"))]
pub use dictation_ui::inputs::{finish_openings, hold_openings, microphone_lists, show_microphones};
pub use elsewhere::{FIX as ELSEWHERE_FIX, STATUS as ELSEWHERE_STATUS};
pub use keeping::{DELETE as DELETE_RECORDINGS, STATUS as RECORDINGS_STATUS};
#[cfg(any(test, feature = "testing"))]
pub use keeping::{keep_recordings, recordings_take};
pub use microphone::{HIDE, MICROPHONE, TURN_ON};
pub(crate) use microphone::{INPUTS, microphone};
#[cfg(test)]
pub(crate) use readiness::start_known;
pub(crate) use readiness::{for_conversation, ready, runs_here, start};
#[cfg(any(test, feature = "testing"))]
pub use readiness::{is_ready, set_on, use_engine, use_model};
pub(crate) use source::source;
pub(crate) use words::status_box;
