//! Nothing here writes what's kept: the app does.

use std::time::Duration;

use dictation::Language;
use sound::InputDevice;

use crate::{About, Place, Within};

/// Taken from as it starts to listen, and let go of unseen if the recording ends before it dictates, as a press of
/// Space too short to dictate does.
pub struct Taken {
    /// At [`dictation::SAMPLE_RATE`], until the last of it has come.
    pub audio: flume::Receiver<Vec<f32>>,
    pub language: Language,
}

pub struct Keeping {
    pub id: String,
    pub place: Place,
    pub about: About,
    pub taken: Taken,
    /// Each with when, from when it began to dictate. [`Said::Ended`] is the last.
    pub said: flume::Receiver<(Duration, Said)>,
}

/// What the person sent from a field, for the app to keep beside what was dictated into it, if the person chose to keep
/// that.
pub struct Sent {
    pub place: Place,
    pub within: Within,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Opened(InputDevice),
    Live(String),
    Final(String),
    Stopped,
    /// What went into another app's field once it was all heard, which stands in for what's sent from one of the app's
    /// own fields.
    Inserted {
        text: String,
        by: InsertedBy,
    },
    Ended {
        how: How,
        error: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertedBy {
    Accessibility,
    Pasting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Heard,
    NothingHeard,
    Cancelled,
    /// Its field was hidden, or reused for something else, or another field dictated.
    FieldGone,
    Failed,
}

impl How {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            How::Heard => "heard",
            How::NothingHeard => "nothing_heard",
            How::Cancelled => "cancelled",
            How::FieldGone => "field_gone",
            How::Failed => "failed",
        }
    }
}
