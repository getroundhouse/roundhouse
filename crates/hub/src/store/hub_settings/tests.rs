use protocol::client::updates::Channel;
use protocol::model::{HubSettings, HubSettingsChange};

use crate::store::tests::store_with_session;
use crate::store::{OneValue, Store, lock, older, schema};

fn keep_awake(on: bool) -> HubSettingsChange {
    HubSettingsChange { keep_awake: Some(on), ..HubSettingsChange::default() }
}

fn allow_asked(on: bool) -> HubSettingsChange {
    HubSettingsChange { allow_asked_in_full_access: Some(on), ..HubSettingsChange::default() }
}

fn browser(on: bool) -> HubSettingsChange {
    HubSettingsChange { browser_on: Some(on), ..HubSettingsChange::default() }
}

fn computer(on: bool) -> HubSettingsChange {
    HubSettingsChange { computer_on: Some(on), ..HubSettingsChange::default() }
}

fn codex_apps(on: bool) -> HubSettingsChange {
    HubSettingsChange { codex_apps_on: Some(on), ..HubSettingsChange::default() }
}

fn auto_update(on: bool) -> HubSettingsChange {
    HubSettingsChange { auto_update: Some(on), ..HubSettingsChange::default() }
}

/// The store [`store_with_session`] opened in `dir`, opened again as the next hub opens it.
fn reopened(dir: &std::path::Path) -> Store {
    Store::open(&dir.join("hub.db"), &dir.join("backups")).unwrap()
}

#[test]
fn a_hub_keeps_its_machine_awake_until_someone_chooses_otherwise_and_then_remembers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    assert!(at_first.keep_awake);
    assert_eq!(store.list_records().unwrap().hub_settings, Some(at_first.clone()));

    let off = store.change_hub_settings(&keep_awake(false)).unwrap();

    assert!(!off.keep_awake);
    assert!(off.rev > at_first.rev, "{} isn't past {}", off.rev, at_first.rev);
    let listed = store.list_records().unwrap();
    assert_eq!(listed.hub_settings, Some(off.clone()));
    assert_eq!(listed.rev, off.rev, "the list is as new as the change");
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), off);
}

#[test]
fn a_change_that_names_no_setting_says_nothing_new() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let off = store.change_hub_settings(&keep_awake(false)).unwrap();

    assert_eq!(store.change_hub_settings(&HubSettingsChange::default()).unwrap(), off);
    assert_eq!(store.list_records().unwrap().rev, off.rev);
}

#[test]
fn a_hub_asks_the_person_about_a_tool_until_someone_chooses_otherwise_and_then_remembers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    assert_eq!(at_first.allow_asked_in_full_access, Some(false));

    let on = store.change_hub_settings(&allow_asked(true)).unwrap();

    assert_eq!(on.allow_asked_in_full_access, Some(true));
    assert!(on.keep_awake, "the other setting is left as it was");
    assert!(on.rev > at_first.rev, "{} isn't past {}", on.rev, at_first.rev);
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), on);
}

/// On every hub, new or updated from before it had the switch, until someone changes it. The browser reaches whatever
/// the hub's machine does, and computer use the person's own apps, so both start off. A hub installed as a service
/// keeps up with releases unless someone says otherwise.
#[test]
fn each_switch_is_as_it_starts_new_or_updated_until_someone_changes_it_and_then_remembers() {
    // Its name, the schema version before it, the change that sets it, where it is in the settings, and what it starts
    // as.
    type Switch = (&'static str, usize, fn(bool) -> HubSettingsChange, fn(&mut HubSettings) -> &mut Option<bool>, bool);
    let switches: [Switch; 5] = [
        (
            "project GitHub accounts on Local",
            schema::BEFORE_LOCAL_PROJECT_GITHUB,
            |on| HubSettingsChange { local_project_github: Some(on), ..Default::default() },
            |settings| &mut settings.local_project_github,
            false,
        ),
        ("the browser", schema::BEFORE_BROWSER_ON, browser, |settings| &mut settings.browser_on, false),
        ("computer use", schema::BEFORE_COMPUTER_ON, computer, |settings| &mut settings.computer_on, false),
        ("Codex apps", schema::BEFORE_CODEX_APPS_ON, codex_apps, |settings| &mut settings.codex_apps_on, false),
        ("updating itself", schema::BEFORE_AUTO_UPDATE, auto_update, |settings| &mut settings.auto_update, true),
    ];
    for (name, before, change, switch, starts) in switches {
        let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = store_with_session(dir.path());
        let mut at_first = store.hub_settings().unwrap();
        let mut updated = older::empty_store_from_before(updated_dir.path(), before).hub_settings().unwrap();

        let changed = store.change_hub_settings(&change(!starts)).unwrap();

        assert_eq!((*switch(&mut at_first), *switch(&mut updated)), (Some(starts), Some(starts)), "{name}");
        assert!(changed.rev > at_first.rev, "{name}: {} isn't past {}", changed.rev, at_first.rev);
        let mut only_it = HubSettings { rev: changed.rev, ..at_first };
        *switch(&mut only_it) = Some(!starts);
        assert_eq!(changed, only_it, "{name}: only it changed");
        drop(store);
        assert_eq!(reopened(dir.path()).hub_settings().unwrap(), changed, "{name}");
    }
}

#[test]
fn migrating_to_channels_selects_stable_and_leaves_automatic_updates_off_when_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let mut db = schema::open_connection(&path).unwrap();
    schema::migrate_to(&mut db, None, schema::BEFORE_LOCAL_PROJECT_GITHUB).unwrap();
    db.execute("UPDATE hub_settings SET auto_update = 0", []).unwrap();
    drop(db);

    let settings = reopened(dir.path()).hub_settings().unwrap();

    assert_eq!(settings.update_channel, Some(Channel::Stable));
    assert_eq!(settings.auto_update, Some(false));
}

/// A hub from before Settings' Providers kept the `gh` login it found on each provider's machines, which the hub that
/// starts forgets, table and all. And it hadn't said which providers GitHub is set up on.
#[test]
fn the_gh_logins_an_older_hub_found_are_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let found = r#"INSERT INTO found_github_logins (provider, login) VALUES ('local', '{"state":"logged_out"}');"#;

    let store = older::store_from_before(dir.path(), schema::BEFORE_GITHUB_SET_UP, found);

    assert_eq!(store.hub_settings().unwrap().github.unwrap().set_up, Vec::<protocol::model::ProviderName>::new());
    let tables: i64 = lock(&store.reader)
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'found_github_logins'", [], OneValue::read)
        .unwrap();
    assert_eq!(tables, 0);
}

#[test]
fn a_hub_is_given_an_id_once_and_keeps_it() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Each runs every migration from nothing, since one of them chooses the ID, and a test's usual store is a copy of
    // one they ran on once.
    let open = |dir: &std::path::Path| Store::open(&dir.join("hub.db"), &dir.join("backups")).unwrap();
    let store = open(first.path());
    let id = store.hub_id().unwrap();
    assert_eq!(id.as_str().len(), 32, "{id}");

    drop(store);
    assert_eq!(open(first.path()).hub_id().unwrap(), id);
    assert_ne!(open(second.path()).hub_id().unwrap(), id, "another hub is another");
}

#[test]
fn changing_other_settings_preserves_a_newer_hubs_channel() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    lock(&store.writer).execute("UPDATE hub_settings SET update_channel = 'beta'", []).unwrap();

    let changed = store.change_hub_settings(&auto_update(false)).unwrap();
    assert_eq!(changed.update_channel, Some(Channel::Unknown));
    let saved: String =
        lock(&store.reader).query_row("SELECT update_channel FROM hub_settings", [], OneValue::read).unwrap();
    assert_eq!(saved, "beta");
}
