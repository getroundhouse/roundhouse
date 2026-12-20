pub use events::TranscriptEvent;

mod answers;
mod chat_questions;
mod diagnostics;
mod drawing;
mod events;
mod find;
mod goals;
pub(crate) use goals::GoalInChat;
pub use goals::Headings;
mod heard;
mod model;
mod outline;
mod proposals;
mod record;
mod sending;
mod shown;
mod starts;
pub(crate) use starts::{Directed, DirectedKind};
#[cfg(any(test, feature = "testing"))]
mod testing;

pub(crate) use record::{AtWork, IdleCache, OpenFollow};

mod view;
pub(crate) use model::{Did, Model, ProposalCall, SubagentRecords};
pub use view::Transcript;
#[cfg(any(test, feature = "testing"))]
use view::rows_and_loaded;
