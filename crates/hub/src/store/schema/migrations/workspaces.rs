use rusqlite::{Transaction, params};
use serde_json::Value;

use crate::store::{ByColumn, Columns, OneValue, StoreError, columns};

/// Where each workspace's repository came from and its worker's environment, as JSON, kept off the client's record,
/// so later operations never ask the provider's program again or flip a workspace between a checkout and a clone.
/// Every workspace created before was made from its repository's checkout on the hub's machine.
pub(super) const PLACEMENT: &str = r#"
    ALTER TABLE workspaces ADD COLUMN repo_source TEXT;
    ALTER TABLE workspaces ADD COLUMN worker_environment TEXT;
    DROP TRIGGER workspaces_rev_on_update;
    CREATE TRIGGER workspaces_rev_on_update
        AFTER UPDATE OF repo_id, name, branch, base_ref, path, status, provider, instance_id, created_at_ms,
            archived_at_ms, setup, port_base, title, title_source, pull_request, user_active_at_ms, comment_draft,
            branches, pull_request_branch, worker_build
        ON workspaces
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE workspaces SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    UPDATE workspaces
        SET repo_source = json_object('kind', 'checkout', 'path', (SELECT path FROM repos WHERE repos.id = workspaces.repo_id)),
            worker_environment = '{"filesystem":"hub","clones":"persistent"}'
        WHERE repo_source IS NULL;
"#;

columns! {
    struct FoundColumns { id, pull_request }
}

/// What GitHub says of it is kept in the hub's cache. JSON's `null` where the hub found none, and NULL until it has
/// looked. One whose address isn't a pull request's on github.com is NULL, so the hub looks for it again.
pub(super) fn pull_request_links(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let named = "SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = 'workspaces_rev_on_update'";
    let revisions: String = tx.query_row(named, [], OneValue::read)?;
    tx.execute_batch(
        "DROP TRIGGER workspaces_rev_on_update;
         ALTER TABLE workspaces ADD COLUMN pull_request_link TEXT;",
    )?;
    tx.execute_batch(&revisions.replace(", pull_request,", ", pull_request_link,"))?;
    let c = FoundColumns::at(0);
    let rows = tx
        .prepare(&format!("SELECT {} FROM workspaces WHERE pull_request IS NOT NULL", FoundColumns::LIST))?
        .query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.pull_request)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut write = tx.prepare("UPDATE workspaces SET pull_request_link = ?2 WHERE id = ?1")?;
    for (id, found) in rows {
        write.execute(params![id, link_of(&found)])?;
    }
    drop(write);
    tx.execute_batch("ALTER TABLE workspaces DROP COLUMN pull_request")?;
    Ok(())
}

/// The pull request link `found` holds, in the order this build writes it, so the first read after the update that
/// finds the same doesn't count as a change. `None` for what isn't one.
fn link_of(found: &str) -> Option<String> {
    /// A pull request's link as this build wrote one, whatever later builds do.
    #[derive(serde::Serialize)]
    struct Link<'a> {
        repository: &'a str,
        number: u64,
        url: &'a str,
        uncommitted: u64,
    }
    let found: Value = serde_json::from_str(found).ok()?;
    if found.is_null() {
        return Some("null".to_string());
    }
    let url = found.get("url")?.as_str()?;
    let number = found.get("number")?.as_u64()?;
    let (owner, name) =
        url.strip_prefix("https://github.com/")?.strip_suffix(&format!("/pull/{number}"))?.split_once('/')?;
    let repository = protocol::model::GithubRepositoryName::new(owner, name).ok()?;
    let uncommitted = found.pointer("/local/uncommitted").and_then(Value::as_u64).unwrap_or_default();
    serde_json::to_string(&Link { repository: repository.as_str(), number, url, uncommitted }).ok()
}

/// Nothing of either is carried: a workspace's branches are known again once its worker next says them.
pub(super) const BRANCHES_OBSERVED: &str = r"
    DROP TRIGGER workspaces_rev_on_update;
    ALTER TABLE workspaces DROP COLUMN branches;
    ALTER TABLE child_worktrees DROP COLUMN branches;
    UPDATE workspaces SET pull_request_link = json_remove(pull_request_link, '$.uncommitted')
        WHERE json_type(pull_request_link) = 'object';
    CREATE TRIGGER workspaces_rev_on_update
        AFTER UPDATE OF repo_id, name, branch, base_ref, path, status, provider, instance_id, created_at_ms,
            archived_at_ms, setup, port_base, title, title_source, pull_request_link, user_active_at_ms, comment_draft,
            pull_request_branch, worker_build
        ON workspaces
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE workspaces SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";

pub(super) const WORKER_BUILD_OBSERVED: &str = r"
    DROP TRIGGER workspaces_rev_on_update;
    ALTER TABLE workspaces DROP COLUMN worker_build;
    CREATE TRIGGER workspaces_rev_on_update
        AFTER UPDATE OF repo_id, name, branch, base_ref, path, status, provider, instance_id, created_at_ms,
            archived_at_ms, setup, port_base, title, title_source, pull_request_link, user_active_at_ms, comment_draft,
            pull_request_branch
        ON workspaces
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE workspaces SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
";

/// What an agent's start of a workspace makes once the workspace is ready, and sends once its setup has ended, in the
/// hub's `PendingStart` form, until it's sent. No client is sent it, so it moves no revision. NULL for every other
/// workspace.
pub(super) const START: &str = "ALTER TABLE workspaces ADD COLUMN start TEXT;";
