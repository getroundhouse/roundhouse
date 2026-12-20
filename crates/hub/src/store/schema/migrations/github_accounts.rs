/// A JSON list of their names. The hub writes it as it starts, before any client reads it, so the `NULL` every hub from
/// before has is never read. It moves the settings' revision.
pub(super) const GITHUB_LEFT_TO_MACHINE: &str = r"
    ALTER TABLE hub_settings ADD COLUMN github_left_to_machine TEXT;
";

/// A JSON list of their names, which the hub writes as it starts, before any client reads it. It moves the settings'
/// revision. The table of each provider's `gh` login goes, since the hub asks no worker for it.
pub(super) const GITHUB_SET_UP: &str = r"
    ALTER TABLE hub_settings ADD COLUMN github_set_up TEXT;
    DROP TABLE found_github_logins;
";

/// Moves the revision as a GitHub account is deleted, so the feed's word that it's gone supersedes every copy of it.
/// An account the person disconnected before, and the settings' naming it as the default, go too, but for an app's
/// installation.
pub(super) const GITHUB_ACCOUNT_REMOVAL: &str = r"
    CREATE TRIGGER github_accounts_rev_on_delete AFTER DELETE ON github_accounts BEGIN
        UPDATE counters SET value = value + 1 WHERE name = 'rev';
    END;
    UPDATE hub_settings SET github_account_id = NULL WHERE github_account_id IN
        (SELECT id FROM github_accounts WHERE login_kind IS NULL AND app_id IS NULL);
    DELETE FROM github_profiles WHERE account_id IN
        (SELECT id FROM github_accounts WHERE login_kind IS NULL AND app_id IS NULL);
    DELETE FROM github_accounts WHERE login_kind IS NULL AND app_id IS NULL;
";

/// Nothing of either is carried to the cache file: the hub asks GitHub again as it starts.
pub(super) const GITHUB_USERS_OBSERVED: &str = r"
    ALTER TABLE github_accounts DROP COLUMN username;
    DROP TABLE github_profiles;
";

/// Nothing of it is carried to the cache file: the hub checks every repository again as it starts.
pub(super) const REACH_OBSERVED: &str = r"
    DROP TABLE github_reach;
";

/// Nothing of them is carried to the cache file: the hub asks GitHub again, as the app, as it starts. What Roundhouse
/// made stays.
pub(super) const APPS_OBSERVED: &str = r"
    ALTER TABLE github_apps DROP COLUMN slug;
    ALTER TABLE github_apps DROP COLUMN name;
    ALTER TABLE github_apps DROP COLUMN owner_id;
    ALTER TABLE github_apps DROP COLUMN owner;
    ALTER TABLE github_apps DROP COLUMN bot_id;
    ALTER TABLE github_apps DROP COLUMN bot;
    ALTER TABLE github_accounts DROP COLUMN installed_on;
";
