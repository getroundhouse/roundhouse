#[cfg(test)]
use rusqlite::Connection;

#[cfg(test)]
use super::StoreError;

#[cfg(test)]
mod before;
mod migrations;
mod progress;

#[cfg(test)]
pub(crate) use before::{
    BEFORE_ACCOUNT_IDENTITY_OBSERVED, BEFORE_ACCOUNT_LIMITS_OBSERVED, BEFORE_APPS_OBSERVED, BEFORE_AUTO_UPDATE,
    BEFORE_BRANCHES_OBSERVED, BEFORE_BROWSER_ON, BEFORE_CHAT_SCHEDULING, BEFORE_CODEX_APPS_ON, BEFORE_COMPUTER_ON,
    BEFORE_FOLLOW_KINDS, BEFORE_FOLLOWS, BEFORE_GITHUB_ACCOUNT_REMOVAL, BEFORE_GITHUB_SET_UP,
    BEFORE_GITHUB_USERS_OBSERVED, BEFORE_INDEPENDENT_IDS, BEFORE_LOCAL_PROJECT_GITHUB, BEFORE_PROJECT_TOOL_SERVERS,
    BEFORE_PULL_REQUEST_LINKS, BEFORE_REACH_OBSERVED, BEFORE_REMOVING_GLOBAL_SERVERS, BEFORE_REPO_LINKS,
    BEFORE_REPOSITORIES, BEFORE_SESSION_CACHE_OBSERVED, BEFORE_SESSION_CONTEXT_OBSERVED, BEFORE_STARTED_BY,
    BEFORE_TASK_KINDS_GIVEN, BEFORE_TITLES_TIDIED, BEFORE_WAIT_READ_OBSERVED, BEFORE_WAITS_AS_FACETS,
    BEFORE_WORKSPACE_PLACEMENT, BEFORE_WORKSPACE_SCRIPTS,
};
#[cfg(test)]
use migration::Migration;
#[cfg(test)]
use migrations::MIGRATIONS;

#[cfg(test)]
mod tests;

mod migration;
#[cfg(test)]
pub(crate) use migration::migrate_to;
pub(crate) use migration::{Database, migrate, migrate_telling, open_connection, open_memdb_connection};
#[cfg(test)]
use migration::{KNOWN, STARTS_AT, migrate_through, schema_version};
pub(crate) use progress::Progress;
