use client_core::this_device::{Layout, Preferences, SidebarPreferences};
use client_core::workspace_order::Sort;
use protocol::model::HubKey;
use update_feed::Channel;

use super::*;

fn file() -> (tempfile::TempDir, SettingsFile) {
    let dir = tempfile::tempdir().unwrap();
    let file = SettingsFile::in_dir(&dir.path().join("data"));
    (dir, file)
}

#[test]
fn what_is_saved_reads_back_the_same() {
    let (_dir, file) = file();
    let chosen = Settings {
        update_channel: Channel::Edge,
        always_expand_thinking: true,
        dictation_microphone: Some(sound::MicrophoneChoice { id: "usb:1".into(), name: "Studio USB Mic".into() }),
        mute_while_dictating: true,
        pause_while_dictating: true,
        keep_in_menu_bar: Some(false),
        ..Settings::default()
    };

    file.write(&chosen).unwrap();

    assert_eq!(file.read(), chosen);
}

#[test]
fn nothing_saved_reads_as_nobody_has_chosen() {
    let (_dir, file) = file();

    assert_eq!(file.read(), Settings::default());
    assert_eq!(Settings::default().update_channel, Channel::Stable);
    assert!(!Settings::default().always_expand_thinking);
    assert!(!Settings::default().mute_while_dictating, "the whole system's sound is left alone until it's chosen");
    assert!(!Settings::default().pause_while_dictating, "other apps are left alone until it's chosen");
}

#[test]
fn notifications_and_their_sound_are_on_unless_turned_off_and_the_menu_bar_is_unchosen() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, r#"{"always_expand_thinking": true}"#).unwrap();

    let settings = file.read();

    assert_eq!(settings.update_channel, Channel::Stable);
    assert!(settings.notify && settings.play_sound);
    assert_eq!(settings.dictation_microphone, None);
    assert_eq!(settings.keep_in_menu_bar, None);
    assert_eq!(settings.sound, Sound::Chime);
}

#[test]
fn an_unknown_update_channel_keeps_the_other_settings_and_follows_stable() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, r#"{"notify": false, "update_channel": "future"}"#).unwrap();

    let settings = file.read();

    assert!(!settings.notify);
    assert_eq!(settings.update_channel, Channel::Stable);
}

#[test]
fn a_sound_a_newer_build_chose_reads_as_chime_and_the_rest_still_reads() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, r#"{"notify": false, "sound": {"bundled": "whistle"}}"#).unwrap();

    let settings = file.read();

    assert!(!settings.notify);
    assert_eq!(settings.sound, Sound::Chime);
}

#[test]
fn a_file_that_cant_be_read_counts_as_nothing_saved() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, "{ not json").unwrap();

    assert_eq!(file.read(), Settings::default());
}

#[test]
fn saving_keeps_what_a_newer_build_wrote() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, r#"{"always_expand_thinking": false, "from_later": [1, 2]}"#).unwrap();

    let mut settings = file.read();
    settings.always_expand_thinking = true;
    file.write(&settings).unwrap();

    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file.path).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({
            "hubs": [],
            "selected_hub": null,
            "computer_access": [],
            "update_channel": "stable",
            "always_expand_thinking": true,
            "notify": true,
            "play_sound": true,
            "sound": "chime",
            "dictation": "ask_first",
            "dictation_language": "auto",
            "dictate_elsewhere": false,
            "mute_while_dictating": false,
            "pause_while_dictating": false,
            "keep_recordings": false,
            "speech": "ask_first",
            "speech_speed": "normal",
            "from_later": [1, 2],
        })
    );
}

#[test]
fn the_shared_sidebar_carries_over_once_for_each_hub_already_paired_and_this_machine() {
    let (dir, file) = file();
    let settings: Settings = serde_json::from_value(serde_json::json!({
        "hubs": [{"hub_key": "studio", "hub_name": "Studio"}, {"hub_key": "den", "hub_name": "Den"}],
        "sidebar_layout": "sections",
        "sidebar_sort": "oldest",
        "sidebar_filter": "one",
        "collapsed_sections": ["routes"],
        "collapsed_projects": ["one"],
        "project_order": ["another", "one"]
    }))
    .unwrap();
    file.write(&settings).unwrap();
    let mut preferences = Preferences::in_dir(dir.path(), |failure| panic!("{failure}"));
    file.read().import_sidebar(&mut preferences);
    let studio = HubKey::from("studio");
    let den = HubKey::from("den");
    let shared = SidebarPreferences {
        layout: Layout::Sections,
        sort: Sort::Oldest,
        filter: Some("one".into()),
        collapsed_sections: ["routes".into()].into(),
        collapsed_projects: ["one".into()].into(),
        project_order: vec!["another".into(), "one".into()],
    };
    assert_eq!(preferences.sidebar(None), Some(&shared));
    assert_eq!(preferences.sidebar(Some(&studio)), Some(&shared));

    preferences.change_sidebar(None, |sidebar| *sidebar = SidebarPreferences::default());
    preferences.change_sidebar(Some(&den), |sidebar| sidebar.filter = None);
    preferences.saved().recv_timeout(waiting::LIMIT).unwrap();

    let mut reopened = Preferences::in_dir(dir.path(), |failure| panic!("{failure}"));
    file.read().import_sidebar(&mut reopened);
    assert_eq!(reopened.sidebar(None), Some(&SidebarPreferences::default()));
    assert_eq!(reopened.sidebar(Some(&studio)), Some(&shared));
    assert_eq!(reopened.sidebar(Some(&den)), Some(&SidebarPreferences { filter: None, ..shared }));
    assert_eq!(reopened.sidebar(Some(&HubKey::from("new"))), None);
}

#[test]
fn an_unknown_sidebar_sort_keeps_the_layout_and_other_settings() {
    let settings: Settings = serde_json::from_value(serde_json::json!({
        "always_expand_thinking": true, "sidebar_sort": "by_colour", "sidebar_layout": "status"
    }))
    .unwrap();
    assert!(settings.always_expand_thinking);
    let mut preferences = Preferences::in_memory();
    settings.import_sidebar(&mut preferences);
    let sidebar = preferences.sidebar(None).unwrap();
    assert_eq!(sidebar.sort, Sort::LastActive);
    assert_eq!(sidebar.layout, Layout::Status);
}

#[test]
fn saving_leaves_nothing_else_in_the_directory() {
    let (_dir, file) = file();

    file.write(&Settings::default()).unwrap();

    let names: Vec<_> =
        std::fs::read_dir(file.path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["settings.json"]);
}

/// A hub saved with a token can't be dialed, so it's left out, and the other settings are kept.
#[test]
fn a_hub_saved_with_a_token_is_left_out_without_resetting_the_other_settings() {
    let (_dir, file) = file();
    let key = "ab".repeat(32);
    let saved = format!(
        r#"{{"notify": false, "hubs": [
            {{"name": "Studio", "hosts": ["studio.local:7867"], "fingerprint": "q3B0", "device": "d1"}},
            {{"hub_name": "Den", "hub_key": "{key}"}}
        ]}}"#
    );
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, saved).unwrap();

    let read = file.read();

    assert!(!read.notify, "the other settings are kept");
    assert_eq!(read.hubs.iter().map(|hub| hub.hub_name.as_str()).collect::<Vec<_>>(), ["Den"]);
}
