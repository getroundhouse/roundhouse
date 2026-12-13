use protocol::model::{CommentDraft, DecisionDraft, NewWorkspaceDraft, WorkspaceId};

use super::*;

mod decisions_and_comments;
mod elsewhere;
mod kinds;
mod new_workspace;
mod retries;
mod typed_last;

mod keeping;
use keeping::{Answer, TIMEOUT, chat, file, hub, keeping_hub, kept, pairs, told, writing};
