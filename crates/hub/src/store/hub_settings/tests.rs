use protocol::client::switches::Switch;
use protocol::client::updates::Channel;
use protocol::model::HubSettings;

use crate::store::tests::store_with_session;
use crate::store::{OneValue, Store, lock, older, schema};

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

    let off = store.seed_switch(Switch::KeepAwake, false).unwrap();

    assert!(!off.keep_awake);
    assert!(off.rev > at_first.rev, "{} isn't past {}", off.rev, at_first.rev);
    let listed = store.list_records().unwrap();
    assert_eq!(listed.hub_settings, Some(off.clone()));
    assert_eq!(listed.rev, off.rev, "the list is as new as the change");
    assert_eq!(store.seed_switch(Switch::KeepAwake, false).unwrap(), off);
    assert_eq!(store.list_records().unwrap().rev, off.rev);
    drop(store);
    assert_eq!(reopened(dir.path()).hub_settings().unwrap(), off);
}

#[test]
fn a_hub_asks_the_person_about_a_tool_until_someone_chooses_otherwise_and_then_remembers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let at_first = store.hub_settings().unwrap();
    assert_eq!(at_first.allow_asked_in_full_access, Some(false));

    let on = store.seed_switch(Switch::AllowAskedInFullAccess, true).unwrap();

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
    type Case = (Switch, usize, fn(&mut HubSettings) -> &mut Option<bool>, bool);
    let switches: [Case; 5] = [
        (Switch::LocalProjectGithub, schema::BEFORE_LOCAL_PROJECT_GITHUB, |s| &mut s.local_project_github, false),
        (Switch::Browser, schema::BEFORE_BROWSER_ON, |s| &mut s.browser_on, false),
        (Switch::Computer, schema::BEFORE_COMPUTER_ON, |s| &mut s.computer_on, false),
        (Switch::CodexApps, schema::BEFORE_CODEX_APPS_ON, |s| &mut s.codex_apps_on, false),
        (Switch::AutomaticUpdates, schema::BEFORE_AUTO_UPDATE, |s| &mut s.auto_update, true),
    ];
    for (setting, before, switch, starts) in switches {
        let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = store_with_session(dir.path());
        let mut at_first = store.hub_settings().unwrap();
        let mut updated = older::empty_store_from_before(updated_dir.path(), before).hub_settings().unwrap();

        let changed = store.seed_switch(setting, !starts).unwrap();

        assert_eq!((*switch(&mut at_first), *switch(&mut updated)), (Some(starts), Some(starts)), "{setting:?}");
        assert!(changed.rev > at_first.rev, "{setting:?}: {} isn't past {}", changed.rev, at_first.rev);
        let mut only_it = HubSettings { rev: changed.rev, ..at_first };
        *switch(&mut only_it) = Some(!starts);
        assert_eq!(changed, only_it, "{setting:?}: only it changed");
        drop(store);
        assert_eq!(reopened(dir.path()).hub_settings().unwrap(), changed, "{setting:?}");
    }
}

/// Client 6's settings can't say whether it's on.
#[test]
fn models_that_need_usage_credits_wait_for_someone_to_turn_them_on_which_the_store_remembers() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let at_first = store.preferences().unwrap();
    assert!(!at_first.usage_credit_models);

    let on = store.seed_switch(Switch::UsageCreditModels, true).unwrap();

    assert!(on.rev > at_first.settings.rev, "{} isn't past {}", on.rev, at_first.settings.rev);
    assert_eq!(HubSettings { rev: on.rev, ..at_first.settings }, on, "only it changed");
    drop(store);
    assert!(reopened(dir.path()).preferences().unwrap().usage_credit_models);
}

#[test]
fn the_public_address_starts_off_new_or_updated_and_is_remembered() {
    let (dir, updated_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = store_with_session(dir.path());
    let updated = older::empty_store_from_before(updated_dir.path(), schema::BEFORE_LOCAL_PROJECT_GITHUB);
    assert!(!store.preferences().unwrap().public_address_on);
    assert!(!updated.preferences().unwrap().public_address_on);

    store.seed_switch(Switch::PublicAddress, true).unwrap();
    drop(store);

    assert!(reopened(dir.path()).preferences().unwrap().public_address_on);
}

#[test]
fn title_updates_start_with_the_first_prompt_only_and_remember_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let updated_dir = tempfile::tempdir().unwrap();
    let updated = older::empty_store_from_before(updated_dir.path(), schema::BEFORE_LOCAL_PROJECT_GITHUB);
    assert!(!store.preferences().unwrap().keep_titles_up_to_date);
    assert!(!updated.preferences().unwrap().keep_titles_up_to_date);
    store.seed_switch(Switch::KeepTitlesUpToDate, true).unwrap();
    drop(store);
    assert!(reopened(dir.path()).preferences().unwrap().keep_titles_up_to_date);
}

#[test]
fn migrating_to_channels_selects_stable_and_leaves_automatic_updates_off_when_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let mut db = schema::open_connection(&path).unwrap();
    schema::migrate_to(&mut db, None, schema::BEFORE_LOCAL_PROJECT_GITHUB).unwrap();
    db.execute("UPDATE hub_settings SET auto_update = 0", []).unwrap();
    drop(db);

    let saved = reopened(dir.path()).preferences().unwrap();

    assert_eq!(saved.channel, Channel::Stable);
    assert_eq!(saved.settings.auto_update, Some(false));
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

    store.seed_switch(Switch::AutomaticUpdates, false).unwrap();
    assert_eq!(store.preferences().unwrap().channel, Channel::Unknown);
    let saved: String =
        lock(&store.reader).query_row("SELECT update_channel FROM hub_settings", [], OneValue::read).unwrap();
    assert_eq!(saved, "beta");
}
