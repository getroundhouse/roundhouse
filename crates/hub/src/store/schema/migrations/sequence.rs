use super::super::migration::Migration::{self, Rust, Sql};
use super::{accounts, drafts, workspaces};

/// What release 0.1.870 left once its migrations had run, as many as [`update_feed::FLOOR`] counts, as SQLite kept it,
/// so a database made from this is the same as one that release left.
pub(in super::super) const AT_FLOOR: &str = include_str!("at_floor.sql");

/// Applied in order after the floor. `PRAGMA user_version` records how many have run, counting the floor's.
pub(in super::super) const MIGRATIONS: &[Migration] = &[
    Sql(super::event_kinds::IN_ORDER),
    Sql(super::todos::TODOS),
    Sql(super::proposals::PROPOSALS),
    Sql(accounts::RESERVES),
    Sql(super::account_defaults::AUTOMATIC),
    Sql(super::session_accounts::PLACED_AUTOMATICALLY),
    Sql(super::session_accounts::NEEDS_AN_ACCOUNT),
    Sql(super::proposals::REVISION_IMAGES),
    Sql(workspaces::PLACEMENT),
    Sql(super::proposals::REVISIONS),
    Sql(super::proposals::WITHDRAWALS),
    Sql(super::conversations::CONVERSATION),
    Sql(super::github_accounts::GITHUB_LEFT_TO_MACHINE),
    Sql(super::github_accounts::GITHUB_SET_UP),
    Sql(super::github_accounts::GITHUB_ACCOUNT_REMOVAL),
    Sql(super::conversations::INTERACTION),
    Sql(super::conversations::REPLIES_HEARD),
    Sql(super::conversations::SETTLED_BY),
    Rust(workspaces::pull_request_links),
    Sql(drafts::DRAFT_TYPED_AT),
    Rust(super::waits::pull_requests_as_facets),
    Sql(accounts::IDENTITY_OBSERVED),
    Sql(accounts::LIMITS_OBSERVED),
    Sql(super::sessions::CONTEXT_OBSERVED),
    Sql(super::sessions::CACHE_OBSERVED),
    Rust(super::waits::reads_observed),
    Sql(super::github_accounts::GITHUB_USERS_OBSERVED),
    Sql(super::github_accounts::REACH_OBSERVED),
    Sql(super::github_accounts::APPS_OBSERVED),
    Sql(workspaces::BRANCHES_OBSERVED),
    Sql(workspaces::WORKER_BUILD_OBSERVED),
    Sql(super::repos::PUSH_AROUND_DROPPED),
    Sql(super::waits::SEEN_DROPPED),
    Rust(super::titles::tidied),
    Sql(super::waits::UNWATCHED_CALLED_OFF),
    Rust(super::tasks::kinds_given),
    Sql(super::tool_servers::TOOL_SERVERS),
    Sql(super::instances::WORKER_TICKETS),
    Rust(super::repos::links),
    Rust(super::repos::without_checkouts),
    // When each client that paired did, and was last seen, by its key, in `paired_devices`.
    Sql(super::devices::PAIRED_DEVICES),
    // Drops `devices`, which held the devices that paired with a token and the hash of each token, since a hub keeps
    // no secret of a device.
    Sql(super::devices::TOKEN_DEVICES_DROPPED),
    Sql(super::browser::BROWSER_ON),
    Sql(super::tool_servers::PROJECT_TOOL_SERVERS),
    Sql(super::follows::WAITS_AS_FOLLOWS),
    Sql(super::follows::TOLD_THROUGH_THE_QUEUE),
    Sql(super::instances::BASE_IMAGES),
    Sql(super::computer::COMPUTER_ON),
    Sql(super::follows::CHANGES_MOVE_THE_CHAT),
    Sql(super::started_by::STARTED_BY),
    Sql(super::follows::KINDS),
    Sql(super::repos::REPOSITORIES),
    Sql(super::instances::IMAGE_COMMITS),
    Sql(super::repos::SHORT_NAMES),
    Rust(super::repos::independent_ids),
    Sql(workspaces::START),
    Sql(accounts::CHATGPT),
    Sql("CREATE TABLE rpc_operations (
        id BLOB PRIMARY KEY NOT NULL,
        input BLOB NOT NULL,
        result TEXT NOT NULL,
        completed_at_ms INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX rpc_operations_by_time ON rpc_operations (completed_at_ms);"),
    Rust(super::transcripts::index),
    Sql(super::instances::PROJECT_MACHINES),
    Sql(super::auto_update::AUTO_UPDATE),
    Sql("CREATE TABLE archives_after_turn (
        workspace_id TEXT PRIMARY KEY NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
        session_id TEXT UNIQUE NOT NULL REFERENCES sessions(id) ON DELETE CASCADE
    ) WITHOUT ROWID;"),
    Rust(super::providers::connections),
    Sql(super::providers::WORKER_LOGINS),
    Sql("ALTER TABLE projects ADD COLUMN github_account TEXT;"),
    Rust(super::transcripts::chat_questions),
    Sql(super::sessions::ARCHIVE_STOPS),
    Sql(super::tool_servers::REMOVE_GLOBAL_SERVERS),
    Sql(super::repos::ARCHIVES),
    Rust(super::transcripts::remove_indexed),
    Sql(super::tool_servers::OAUTH_CLIENTS),
    Sql("ALTER TABLE projects ADD COLUMN workspace_scripts TEXT NOT NULL DEFAULT '{}';
         UPDATE project_machines SET settings=json_remove(settings,'$.setup','$.archive');"),
    Sql("CREATE TABLE system_clis (agent TEXT PRIMARY KEY NOT NULL);
         CREATE TABLE machine_agent_logins (
             provider TEXT NOT NULL REFERENCES machine_providers(id) ON DELETE CASCADE,
             instance TEXT NOT NULL, agent TEXT NOT NULL, machine TEXT NOT NULL,
             identity TEXT NOT NULL, read_at_ms INTEGER NOT NULL,
             PRIMARY KEY(provider,instance,agent)
         ) WITHOUT ROWID;"),
    Sql(super::codex_apps::CODEX_APPS_ON),
    Sql("ALTER TABLE hub_settings ADD COLUMN local_project_github INTEGER NOT NULL DEFAULT 0;"),
    Sql(include_str!("chat_execution.sql")),
    Sql("ALTER TABLE events ADD COLUMN occurred_at_ms INTEGER;
         ALTER TABLE events ADD COLUMN worker_clock INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE events ADD COLUMN replayed INTEGER NOT NULL DEFAULT 0;"),
    Sql(include_str!("queued_selection.sql")),
    Sql(include_str!("composer_selection.sql")),
    Sql(include_str!("model_preferences.sql")),
    Sql(include_str!("local_storage.sql")),
    Sql("ALTER TABLE diff_comments ADD COLUMN line_range TEXT;"),
    Rust(super::command_output::install),
    Sql(include_str!("sidebar.sql")),
    Sql("ALTER TABLE hub_settings ADD COLUMN update_channel TEXT NOT NULL DEFAULT 'stable';"),
    Sql(include_str!("computer_grants.sql")),
    Sql("ALTER TABLE hub_settings ADD COLUMN public_address_on INTEGER NOT NULL DEFAULT 0;"),
    Sql("ALTER TABLE hub_settings ADD COLUMN usage_credit_models INTEGER NOT NULL DEFAULT 0;"),
];
