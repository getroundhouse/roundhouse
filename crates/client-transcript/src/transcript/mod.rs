pub use events::TranscriptEvent;

mod answers;
mod at_work;
mod chat_questions;
mod computer;
pub(crate) mod connection;
mod connection_tab;
pub use connection::chat_disconnected;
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
pub use outline::{OutlineClick, OutlineFeedback};
mod passages;
mod pending;
mod pictures;
mod proposals;
mod record;
mod sending;
mod servers;
pub(crate) use servers::{ServerMark, server_review};
mod setup;
pub use setup::SetupAction;
pub(crate) use setup::SetupInChat;
mod shown;
mod standing;
mod starts;
pub(crate) use starts::{Directed, DirectedKind};
#[cfg(any(test, feature = "testing"))]
mod testing;

pub(crate) use at_work::{AtWork, FollowStatus, IdleCache};

mod view;
mod window;
pub(crate) use model::{Did, Model, ProposalCall};
pub use view::Transcript;
