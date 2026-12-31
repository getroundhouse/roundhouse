//! SQLite chat storage.

#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use protocol::model::Seq;

mod accounts;
mod approvals;
mod archive_after_turn;
mod attachments;
mod background;
mod backup;
mod builds;
mod chat_lists;
mod chat_meta;
mod control_state;
mod prompt_queue;
pub(crate) use chat_lists::{Fact, Index as WorkspaceIndexReader, View, WorkspaceFact};
mod children;
pub(crate) mod columns;
mod comments;
mod computer_grants;
mod drafts;
mod error;
mod events;
#[cfg(test)]
mod find;
mod follows;
mod github_accounts;
mod github_apps;
mod github_sign_ins;
mod hub_settings;
mod machine_info;
pub(crate) use hub_settings::Preference;
pub use hub_settings::Preferences;
mod instances;
mod lines;
mod local_storage;
pub(crate) use local_storage::{CloneLocation, LocalPlacement};
pub(crate) use machine_info::AmbientLogins;
mod logins;
mod made;
mod memory;
#[cfg(any(test, feature = "testing"))]
mod migrated;
mod model_preferences;
mod new_workspace_draft;
pub(crate) mod operations;
use operations::Saved;
#[cfg(test)]
pub(crate) mod older;
mod prompts;
mod proposals;
mod providers;
mod questions;
mod queue;
mod reading;
mod records;
pub(crate) use records::CatalogSnapshot;
mod replies_heard;
mod repos;
pub(crate) use repos::Deleted;
mod run_logins;
#[cfg(test)]
mod same_again;
pub(crate) mod scheduling;
pub use scheduling::Submitted;
pub(crate) use scheduling::{Closing, Committed, FromWorker, InTheWay, Report, RunLaunch, Schedule};
mod schema;
mod search;
#[cfg(test)]
pub(crate) use schema::{
    BEFORE_ACCOUNT_IDENTITY_OBSERVED, BEFORE_ACCOUNT_LIMITS_OBSERVED, BEFORE_APPS_OBSERVED, BEFORE_AUTO_UPDATE,
    BEFORE_BRANCHES_OBSERVED, BEFORE_GITHUB_SET_UP, BEFORE_GITHUB_USERS_OBSERVED, BEFORE_REACH_OBSERVED,
    BEFORE_SESSION_CACHE_OBSERVED, BEFORE_SESSION_CONTEXT_OBSERVED, migrate_to, open_connection,
};
mod chats;
#[cfg(any(test, feature = "testing"))]
mod seeding;
#[cfg(any(test, feature = "testing"))]
pub use scheduling::ChatSeed;
mod sent;
mod sidebar;
mod started_by;
mod starts;
mod still_there;
mod subagents;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod titles;
mod tool_servers;
mod tools;
#[cfg(test)]
mod transaction_tests;
mod worker_logins;
pub(crate) use worker_logins::WorkerLogin;
mod lifecycle;
mod workspaces;

pub use accounts::Launched;
pub(crate) use archive_after_turn::ArchiveAfterTurn;
pub use attachments::AddedBy;
pub use backup::copy;
pub(crate) use chats::{Chat, ChatLogin, Creation, DiagnosticChat, NewChat, PromptTarget};
pub use comments::Commented;
pub(crate) use devices::paired_before;
pub use error::{BackupError, StoreError};
pub(crate) use events::{AgentLog, FindView, Loaded, ReaderError};
pub use events::{Places, cancelled_approval};
pub use follows::{FollowAsked, Judged, StackPlace, Told, ToldOf, ToldProblem};
pub(crate) use github_accounts::{GithubConnected, GithubConnecting, GithubRemoved};
pub(crate) use github_apps::GithubAppMaking;
pub(crate) use github_sign_ins::{GithubApproved, GithubApproving, StartedSignIn};
pub use instances::{BaseImage, InstanceStage, RecordedInstance};
pub(crate) use instances::{WorkerAdmission, WorkerScope};
pub(crate) use logins::{Connected, Connecting, Held, IdFrom};
pub use made::{Made, MadeByRequest};
pub use proposals::{AnswerToKeep, NewRevision, Revising, Withdrawing};
pub(crate) use repos::{AddedProject, Renaming, checked_name};
pub use repos::{RepoToLink, RepoToRead};
pub(crate) use run_logins::{LaunchLogin, Placed};
pub use starts::{FilesLetGo, PendingStart, StartRecorded};
pub(crate) use still_there::Record;
pub(crate) use titles::{Renamed, TitleTarget};
pub use titles::{Retitle, Retitled};
pub(crate) use tool_servers::{AddingToolServer, Binding, EditingToolServer, InProjects, KnownBy, OAuthClient};
pub(crate) use workspaces::PollWorkspace;
pub use workspaces::{Ended, Move, WorkspacePlacement};

mod database;
use columns::{At, ByColumn, Column, Columns, OneValue, columns};
pub use database::{Appended, Store, now_ms};
pub(crate) use database::{Scan, later_ms};
use database::{
    current_rev, json_at, json_from, lock, maybe_text_at, place_column, place_of, required_json_at, rev_of, seq_column,
    seq_of, text_at, text_from, text_of,
};
#[cfg(any(test, feature = "testing"))]
pub use migrated::{give_a_migrated_database, migrated_for_memory};
pub(crate) use questions::QuestionChange;

mod devices;
