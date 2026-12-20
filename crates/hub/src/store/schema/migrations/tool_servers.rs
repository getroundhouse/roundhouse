/// Which two names can't both be had is the hub's to check, as `protocol` says, so nothing here makes one unique.
/// `secret_file` is NULL for one that doesn't know the person.
pub(super) const TOOL_SERVERS: &str = r"
    CREATE TABLE tool_servers (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        url TEXT NOT NULL,
        auth TEXT NOT NULL,
        secret_file TEXT,
        rev INTEGER NOT NULL DEFAULT 0
    );
    CREATE TRIGGER tool_servers_rev_on_insert AFTER INSERT ON tool_servers BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE tool_servers SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    CREATE TRIGGER tool_servers_rev_on_update AFTER UPDATE ON tool_servers WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE tool_servers SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
    END;
    CREATE TRIGGER tool_servers_rev_on_delete AFTER DELETE ON tool_servers BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
    END;
";

/// Which tool servers each project has. A server's `projects` is `every`, or `only` for those `project_tool_servers`
/// has a row of it for, so a project or a server that goes takes its rows with it. Every server from before is in every
/// project, as it was. A project's record lists its servers, so whatever changes the list moves the project's revision.
pub(super) const PROJECT_TOOL_SERVERS: &str = r"
    ALTER TABLE tool_servers ADD COLUMN projects TEXT NOT NULL DEFAULT 'every';
    CREATE TABLE project_tool_servers (
        repo_id TEXT NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
        server_id TEXT NOT NULL REFERENCES tool_servers(id) ON DELETE CASCADE,
        PRIMARY KEY (repo_id, server_id)
    );
    CREATE TRIGGER repos_rev_on_project_tool_server_added AFTER INSERT ON project_tool_servers BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.repo_id;
    END;
    CREATE TRIGGER repos_rev_on_project_tool_server_removed AFTER DELETE ON project_tool_servers BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = OLD.repo_id;
    END;
    CREATE TRIGGER repos_rev_on_tool_server_of_every_added AFTER INSERT ON tool_servers
        WHEN NEW.projects = 'every' BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev');
    END;
    CREATE TRIGGER repos_rev_on_tool_server_of_every_removed AFTER DELETE ON tool_servers
        WHEN OLD.projects = 'every' BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev');
    END;
";

/// Startup removes the credential files that no remaining server uses.
pub(super) const REMOVE_GLOBAL_SERVERS: &str = "DELETE FROM tool_servers WHERE projects = 'every';";

/// Registrations survive their last server. The file contains the secret alone.
pub(super) const OAUTH_CLIENTS: &str = "
    CREATE TABLE oauth_clients (
        id INTEGER PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        issuer TEXT NOT NULL,
        client_id TEXT NOT NULL,
        name TEXT NOT NULL,
        secret_file TEXT,
        rev INTEGER NOT NULL DEFAULT 0,
        UNIQUE(project_id, issuer, client_id)
    );
    ALTER TABLE tool_servers ADD COLUMN oauth_client INTEGER REFERENCES oauth_clients(id);
    CREATE INDEX servers_by_oauth_client ON tool_servers(oauth_client);
    CREATE TRIGGER oauth_clients_rev_on_insert AFTER INSERT ON oauth_clients BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE oauth_clients SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
    END;
    CREATE TRIGGER oauth_clients_rev_on_update AFTER UPDATE ON oauth_clients WHEN NEW.rev = OLD.rev BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
        UPDATE oauth_clients SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE id = NEW.id;
    END;
    CREATE TRIGGER oauth_clients_rev_on_delete AFTER DELETE ON oauth_clients BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
    END;
";
