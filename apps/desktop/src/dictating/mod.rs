//! Dictation in the composer: holding a key or pressing the microphone records what the person says, which shows
//! dimmed under what's typed as it's heard, and goes into the draft at the cursor once each sentence of it is final, as
//! `docs/spec/chats.md` says. `dictation` hears it. Here is what the app holds of it: the person's choice, how it
//! stands as it follows that choice, from downloading and preparing the model to ready, Space held to dictate, and
//! whether holding the right Command key dictates into other apps. Each recording is its composer's, in
//! `workspace_pane/dictating.rs`, or the other app's, in `dictation_ui`.

mod deleting;
pub(crate) mod elsewhere;
pub(crate) mod keeping;
mod microphone;
mod readiness;
mod source;
mod words;

pub(crate) use client_ui::dictation_model::{observe, observe_in, observe_progress, retry};
pub use client_ui::dictation_status::{DELETE, RETRY, STATUS};
pub use elsewhere::{FIX as ELSEWHERE_FIX, STATUS as ELSEWHERE_STATUS};
pub use keeping::{DELETE as DELETE_RECORDINGS, STATUS as RECORDINGS_STATUS};
#[cfg(any(test, feature = "testing"))]
pub use keeping::{keep_recordings, recordings_take};
pub(crate) use microphone::microphone;
pub use microphone::{HIDE, MICROPHONE, TURN_ON};
pub(crate) use readiness::{for_conversation, ready, runs_here, start};
#[cfg(any(test, feature = "testing"))]
pub use readiness::{is_ready, set_on, use_engine, use_model};
pub(crate) use source::source;
pub(crate) use words::status_box;
