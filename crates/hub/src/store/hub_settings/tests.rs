use protocol::model::HubSettingsChange;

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

/// It reaches whatever the hub's machine does, so it's off on every hub, new or updated, until someone turns it on.
#[test]
fn a_hubs_browser_is_off_new_or_updated_until_someone_turns_it_on_and_then_remembers() {
    let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    let updated = older::store_from_before(updated_dir.path(), schema::BEFORE_BROWSER_ON, "").hub_settings().unwrap();

    let on = store.change_hub_settings(&browser(true)).unwrap();

    assert_eq!((at_first.browser_on, updated.browser_on), (Some(false), Some(false)));
    assert_eq!(on.browser_on, Some(true));
    assert!(on.keep_awake && on.allow_asked_in_full_access == Some(false), "the other settings are left as they were");
    assert!(on.rev > at_first.rev, "{} isn't past {}", on.rev, at_first.rev);
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), on);
}

/// Agents would use the person's own apps, so it's off on every hub, new or updated, until someone turns it on.
#[test]
fn computer_use_is_off_new_or_updated_until_someone_turns_it_on_and_then_remembers() {
    let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    let updated = older::store_from_before(updated_dir.path(), schema::BEFORE_COMPUTER_ON, "").hub_settings().unwrap();

    let on = store.change_hub_settings(&computer(true)).unwrap();

    assert_eq!((at_first.computer_on, updated.computer_on), (Some(false), Some(false)));
    assert_eq!(on.computer_on, Some(true));
    assert_eq!(
        (on.keep_awake, on.browser_on),
        (at_first.keep_awake, at_first.browser_on),
        "the others are as they were"
    );
    assert!(on.rev > at_first.rev, "{} isn't past {}", on.rev, at_first.rev);
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), on);
}

/// A hub installed as a service keeps up with releases unless someone says otherwise, one from before it could too.
#[test]
fn a_hub_updates_itself_new_or_updated_until_someone_turns_it_off_and_then_remembers() {
    let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    let updated =
        older::empty_store_from_before(updated_dir.path(), schema::BEFORE_AUTO_UPDATE).hub_settings().unwrap();

    let off = store.change_hub_settings(&auto_update(false)).unwrap();

    assert_eq!((at_first.auto_update, updated.auto_update), (Some(true), Some(true)));
    assert_eq!(off.auto_update, Some(false));
    assert_eq!(
        (off.keep_awake, off.browser_on, off.computer_on),
        (at_first.keep_awake, at_first.browser_on, at_first.computer_on),
        "the others are as they were"
    );
    assert!(off.rev > at_first.rev, "{} isn't past {}", off.rev, at_first.rev);
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), off);
}

/// A hub from before it recorded them has none, so every client takes every provider as set up until the hub that
/// starts records them.
#[test]
fn the_providers_left_to_their_machines_and_set_up_are_on_the_settings_once_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let store = older::store_from_before(dir.path(), schema::BEFORE_GITHUB_LEFT_TO_MACHINE, "");
    let before = store.hub_settings().unwrap();

    let (left, set_up) = (["vms".into(), "local".into()], ["keyed".into(), "incus".into()]);
    let recorded = store.record_github_providers(&left, &set_up).unwrap().unwrap();
    let again = store.record_github_providers(&["local".into(), "vms".into()], &set_up).unwrap();

    let github = recorded.github.as_ref().unwrap();
    assert!(before.github.unwrap().sets_up(&"local".into()));
    assert_eq!(github.left_to_machine, ["local".into(), "vms".into()]);
    assert_eq!(github.set_up, ["keyed".into(), "incus".into()]);
    assert!(!github.sets_up(&"local".into()) && github.sets_up(&"incus".into()));
    assert!(recorded.rev > before.rev);
    assert_eq!(again, None);
    assert_eq!(store.list_records().unwrap().hub_settings, Some(recorded));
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
