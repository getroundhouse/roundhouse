use protocol::model::{RepoLink, RepoUrl};
use rusqlite::{Transaction, params};

use crate::store::{ByColumn, Columns, OneValue, StoreError, columns};

/// Nothing has read or written it since the hub left GitHub to the machine on the local provider, and a hub that did
/// refuses a database from a newer build, so nothing is carried.
pub(super) const PUSH_AROUND_DROPPED: &str = r"
    ALTER TABLE repos DROP COLUMN push_around;
";

columns! {
    struct AddressColumns { id, url }
}

/// Adds each repository's link, as JSON, which moves its revision. A repository whose address a worker read before is
/// linked by it at once where it isn't on github.com, and one on github.com is left to the hub, which asks GitHub as
/// it starts.
pub(super) fn links(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(
        "ALTER TABLE repos ADD COLUMN link TEXT;
         DROP TRIGGER repos_rev_on_update;
         CREATE TRIGGER repos_rev_on_update AFTER UPDATE OF name, path, url, link, created_at_ms ON repos
             WHEN NEW.rev = OLD.rev BEGIN
             UPDATE counters SET value = value + 1 WHERE name = 'rev';
             UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
         END;",
    )?;
    let c = AddressColumns::at(0);
    let rows = tx
        .prepare(&format!("SELECT {} FROM repos WHERE url IS NOT NULL", AddressColumns::LIST))?
        .query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.url)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut write = tx.prepare("UPDATE repos SET link = ?2 WHERE id = ?1")?;
    // An address that can't be one, which only a database changed by hand holds, is left for the hub to refuse as it
    // reads the row.
    let plain = rows.into_iter().filter_map(|(id, url)| Some((id, RepoUrl::try_from(url).ok()?)));
    for (id, url) in plain.filter(|(_, url)| url.on_github().is_none()) {
        write.execute(params![id, serde_json::to_string(&RepoLink::Plain { url })?])?;
    }
    Ok(())
}

/// A repository added only by its link has no checkout, so such a row has an address.
///
/// SQLite can't drop a `NOT NULL` with `ALTER TABLE`, and rebuilding the table under a transaction would break every
/// workspace's reference to it, since foreign keys are on. So this edits the table's definition in place, as SQLite's
/// own procedure does (<https://www.sqlite.org/lang_altertable.html#otheralter>), and raises the schema's version so
/// every connection reads it again.
pub(super) fn without_checkouts(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let version: i64 = tx.pragma_query_value(None, "schema_version", OneValue::read)?;
    tx.pragma_update(None, "writable_schema", true)?;
    let edited = tx.execute(
        "UPDATE sqlite_schema SET sql = replace(sql, 'path TEXT NOT NULL UNIQUE', 'path TEXT UNIQUE')
             WHERE type = 'table' AND name = 'repos' AND sql LIKE '%path TEXT NOT NULL UNIQUE%'",
        [],
    )?;
    tx.pragma_update(None, "writable_schema", false)?;
    if edited != 1 {
        // Only a database changed by hand has another, which is left as it is.
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    tx.pragma_update(None, "schema_version", version + 1)?;
    Ok(())
}

/// Keep the project IDs and their references. The first repository temporarily shares its project's ID
/// until `independent_ids` moves the references together. Clearing and renaming the checkout column keeps
/// its unique constraint for the add request without rebuilding a table other records refer to.
pub(super) const REPOSITORIES: &str = r"
    ALTER TABLE hub_settings ADD COLUMN clones TEXT;
    DROP TRIGGER repos_rev_on_update;
    ALTER TABLE repos RENAME TO projects;
    CREATE TABLE repositories (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        added_by TEXT UNIQUE,
        name TEXT NOT NULL,
        path TEXT,
        url TEXT,
        url_to_read INTEGER NOT NULL DEFAULT 0,
        link TEXT,
        rev INTEGER NOT NULL DEFAULT 0,
        UNIQUE (project_id, position),
        UNIQUE (project_id, path)
    );
    INSERT INTO repositories (id, project_id, position, name, path, url, url_to_read, link, rev)
        SELECT id, id, 0, name, path, url, url_to_read, link, rev FROM projects;

    UPDATE projects SET path = NULL;
    ALTER TABLE projects RENAME COLUMN path TO client_request_id;
    ALTER TABLE projects DROP COLUMN url;
    ALTER TABLE projects DROP COLUMN url_to_read;
    ALTER TABLE projects DROP COLUMN link;
    CREATE TRIGGER projects_rev_on_update AFTER UPDATE OF name, created_at_ms ON projects
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE projects SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
    END;
    CREATE TRIGGER repositories_rev_on_insert AFTER INSERT ON repositories BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repositories SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
    END;
    CREATE TRIGGER repositories_rev_on_update AFTER UPDATE OF name, path, url, link ON repositories
        WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repositories SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
        UPDATE projects SET rev = (SELECT value FROM counters WHERE name = 'rev')
            WHERE id = NEW.project_id AND NEW.position = 0;
    END;
    CREATE TRIGGER repositories_rev_on_delete AFTER DELETE ON repositories BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
    END;

    ALTER TABLE workspaces ADD COLUMN repository_id TEXT REFERENCES repositories(id);
    UPDATE workspaces SET repository_id = repo_id;
    CREATE TRIGGER workspace_repository_on_insert BEFORE INSERT ON workspaces
        WHEN NOT EXISTS (SELECT 1 FROM repositories WHERE id = NEW.repository_id AND project_id = NEW.repo_id)
        BEGIN SELECT RAISE(ABORT, 'repository outside project'); END;
    CREATE TRIGGER workspace_repository_on_update BEFORE UPDATE OF repo_id, repository_id ON workspaces
        WHEN NOT EXISTS (SELECT 1 FROM repositories WHERE id = NEW.repository_id AND project_id = NEW.repo_id)
        BEGIN SELECT RAISE(ABORT, 'repository outside project'); END;
";

/// Keep a shared short name reserved when a later addition needs a distinct folder too.
pub(super) const SHORT_NAMES: &str = "ALTER TABLE repositories ADD COLUMN short_name TEXT;";

/// Projects keep their IDs. Move only repositories that still share one with their project, including
/// ones added by a hub that already split the records. Check foreign keys once both sides have moved.
pub(super) fn independent_ids(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(
        "ALTER TABLE workspaces RENAME COLUMN repo_id TO project_id;
         ALTER TABLE project_tool_servers RENAME COLUMN repo_id TO project_id;
         DROP INDEX base_images_by_repo;
         CREATE INDEX base_images_by_project ON base_images(project_id);
         PRAGMA defer_foreign_keys = ON;",
    )?;
    let projects = tx
        .prepare("SELECT id FROM repositories WHERE id = project_id")?
        .query_map([], OneValue::read::<String>)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut change = tx.prepare("UPDATE repositories SET id = ?2 WHERE id = ?1")?;
    let mut workspaces =
        tx.prepare("UPDATE workspaces SET repository_id = ?2 WHERE project_id = ?1 AND repository_id = ?1")?;
    let mut images = tx.prepare(
        "UPDATE base_images SET commits = (
             SELECT json_group_object(CASE WHEN key = ?1 THEN ?2 ELSE key END, value) FROM json_each(commits)
         ) WHERE project_id = ?1 AND commits IS NOT NULL",
    )?;
    let mut draft = tx.prepare(
        "UPDATE new_workspace_draft SET draft = json_replace(draft, '$.repository_id', ?2)
         WHERE json_valid(draft) AND json_extract(draft, '$.repository_id') = ?1",
    )?;
    for project in projects {
        let repository = uuid::Uuid::new_v4().to_string();
        let ids = [project.as_str(), repository.as_str()];
        change.execute(ids)?;
        workspaces.execute(ids)?;
        images.execute(ids)?;
        draft.execute(ids)?;
    }
    Ok(())
}

/// Keep the repository row for archived workspaces. A membership change also changes the
/// project, whose revision guards a save made from a possibly older list.
pub(super) const ARCHIVES: &str = r"
    ALTER TABLE projects ADD COLUMN archived INTEGER;
    ALTER TABLE repositories ADD COLUMN detached INTEGER NOT NULL DEFAULT 0;
    CREATE TRIGGER archived_project_rev AFTER UPDATE OF archived ON projects
        WHEN NEW.archived IS NOT OLD.archived BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE projects SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
    END;
    CREATE TRIGGER repository_membership_rev AFTER UPDATE OF detached ON repositories
        WHEN NEW.detached != OLD.detached BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repositories SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
        UPDATE projects SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.project_id;
    END;
";
