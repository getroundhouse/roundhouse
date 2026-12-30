use protocol::model::Rev;

use super::super::tests::store_with_chat;
use super::super::{OneValue, Store, lock};
use super::{chats, github, hub, proposals, workspaces};

struct Row {
    table: &'static str,
    what: &'static str,
    /// On a store that has the repository `r`, its workspace `w`, and the chat `s`.
    given: fn(&Store),
    write: Writing,
    rev: Revision,
}

type Writing = fn(&Store) -> Said;
type Revision = fn(&Store) -> Rev;

const fn row(table: &'static str, what: &'static str, given: fn(&Store), write: Writing, rev: Revision) -> Row {
    Row { table, what, given, write, rev }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Said {
    Changed(bool),
    Record(String),
}

impl Said {
    pub(super) fn record(record: &impl std::fmt::Debug) -> Self {
        Self::Record(format!("{record:?}"))
    }

    fn again(&self) -> Self {
        match self {
            Self::Changed(_) => Self::Changed(false),
            Self::Record(_) => self.clone(),
        }
    }
}

/// Tables whose records have a revision, and no write that leaves it when it holds what the record holds, with why.
const NONE_REPEATED: &[(&str, &str)] = &[(
    "github_apps",
    "an app's record is made once and removed, and what GitHub says of it is an observation, whose change changes \
     nothing on the record",
)];

const ROWS: &[Row] = &[
    row("oauth_clients", "client name", hub::client, hub::rename_client, hub::client_rev),
    row("repositories", "its address", nothing, workspaces::read_address, workspaces::repository),
    row("projects", "its address, read", nothing, workspaces::read_address, workspaces::repo),
    row("projects", "its AWS role", nothing, workspaces::aws_role, workspaces::repo),
    row("workspaces", "its setup", nothing, workspaces::setup, workspaces::workspace),
    row("workspaces", "its branch", nothing, workspaces::branch, workspaces::workspace),
    row("diff_comments", "its text, edited", workspaces::commented, workspaces::edit, workspaces::comment),
    row("chats", "read through", chats::replied, chats::read, chats::chat),
    row("chats", "marked unread", chats::replied_and_read, chats::unread, chats::chat),
    row("chats", "a draft", nothing, chats::draft, chats::chat),
    row("chats", "its draft cleared", chats::drafted, chats::no_draft, chats::chat),
    row("chat_questions", "an answer draft", chats::asked, chats::answer_draft, chats::question),
    row("chat_questions", "its draft cleared", chats::answer_drafted, chats::no_answer_draft, chats::question),
    row("chats", "a prompt queued", nothing, chats::queue, chats::chat),
    row("hub_settings", "keeping awake", nothing, hub::awake, hub::settings),
    row("hub_settings", "allowing what's asked", nothing, hub::allow, hub::settings),
    row("model_preferences", "the starting level", nothing, hub::starting_level, hub::preferences),
    row("hub_settings", "turning the browser on", nothing, hub::browser, hub::settings),
    row("hub_settings", "turning computer use on", nothing, hub::computer, hub::settings),
    row("hub_settings", "turning Codex apps on", nothing, hub::codex_apps, hub::settings),
    row("hub_settings", "offering models that need usage credits", nothing, hub::credit_models, hub::settings),
    row("hub_settings", "having a public address", nothing, hub::public_address, hub::settings),
    row("hub_settings", "keeping titles up to date", nothing, hub::title_updates, hub::settings),
    row("hub_settings", "projects' AWS roles on Local", nothing, hub::local_project_aws, hub::settings),
    row("hub_settings", "turning updating itself off", nothing, hub::auto_update, hub::settings),
    row("hub_settings", "what workers are sent", nothing, hub::sent, hub::settings),
    row("hub_settings", "the GitHub default", github::by_token, hub::no_default, hub::settings),
    row("accounts", "its reserve", hub::ada, hub::reserve, hub::account),
    row("subagents", "its model", chats::started, chats::model, chats::subagent),
    row("replies_heard", "how a reply ended, said again", nothing, chats::reply_heard, chats::reply_heard_rev),
    row("subagents", "what it holds", chats::started, chats::holds, chats::subagent),
    row("new_workspace_draft", "a draft", nothing, hub::new_draft, hub::new_draft_rev),
    row("child_worktrees", "removed", workspaces::made_child, workspaces::remove_child, workspaces::child),
    row("github_accounts", "its login cleared", github::by_token, github::clear, github::account),
    row("github_accounts", "signing in again", github::signed_in, github::needs, github::account),
    row("github_sign_ins", "where it's got to", github::waiting, github::refused, github::sign_in),
    row("tool_servers", "its name", hub::tool_server, hub::edit_name, hub::tool_server_rev),
    row("tool_servers", "all that's edited", hub::tool_server, hub::edit, hub::tool_server_rev),
    row("tool_servers", "how it knows the person", hub::tool_server, hub::needs_sign_in, hub::tool_server_rev),
    row("proposals", "made again by its ask", nothing, proposals::propose, proposals::proposal),
    row("proposals", "answered again by its request", proposals::proposed, proposals::answer, proposals::proposal),
    row("proposals", "revised again by its ask", proposals::proposed, proposals::revise, proposals::proposal),
    row("proposals", "withdrawn again", proposals::proposed, proposals::withdraw, proposals::proposal),
];

/// Each table with a revision is either among the rows or says why it isn't, so a record with a revision can't be
/// added without a row.
#[test]
fn writing_what_a_record_holds_already_leaves_its_revision_and_the_hubs() {
    let dir = tempfile::tempdir().unwrap();
    let tables = with_revisions(&store_with_chat(dir.path()));
    for table in &tables {
        let listed = ROWS.iter().any(|row| row.table == table) || NONE_REPEATED.iter().any(|(t, _)| t == table);
        assert!(listed, "{table} has a revision, and no row says what writing the same again does to it");
    }
    let named = ROWS.iter().map(|row| row.table).chain(NONE_REPEATED.iter().map(|(table, _)| *table));
    for table in named {
        assert!(tables.iter().any(|t| t == table), "{table} has no revision, so its row tests nothing");
    }

    for row in ROWS {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        (row.given)(&store);
        let before = store.list_records().unwrap().rev;

        let said = (row.write)(&store);
        let (first, listed) = ((row.rev)(&store), store.list_records().unwrap().rev);
        let said_again = (row.write)(&store);

        let name = format!("{}, {}", row.table, row.what);
        assert!(first > before, "{name}: the first write is a change, so it moves {before} on, but it's {first}");
        assert_ne!(said, Said::Changed(false), "{name}: the first write says it changed nothing");
        assert_eq!(said_again, said.again(), "{name}: the same again says it changed the record");
        assert_eq!((row.rev)(&store), first, "{name}: the same again moved the record's revision");
        assert_eq!(store.list_records().unwrap().rev, listed, "{name}: the same again moved the hub's revision");
    }
}

fn with_revisions(store: &Store) -> Vec<String> {
    let conn = lock(&store.reader);
    let select = "SELECT m.name FROM sqlite_master AS m JOIN pragma_table_info(m.name) AS c
                  WHERE m.type = 'table' AND c.name = 'rev'";
    let mut statement = conn.prepare(select).unwrap();
    statement.query_map([], OneValue::read).unwrap().map(Result::unwrap).collect()
}

fn nothing(_: &Store) {}
