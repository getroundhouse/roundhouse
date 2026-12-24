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
        sidebar_sort: Sort::Oldest,
        sidebar_layout: crate::sidebar::Layout::Sections,
        sidebar_filter: Some(ProjectId::from("one")),
        collapsed_sections: BTreeSet::from([protocol::model::SectionId::from("routes")]),
        collapsed_projects: BTreeSet::from([ProjectId::from("one"), ProjectId::from("another")]),
        project_order: vec![ProjectId::from("another"), ProjectId::from("one")],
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
            "update_channel": "stable",
            "always_expand_thinking": true,
            "sidebar_sort": "last_active",
            "sidebar_layout": "project",
            "collapsed_sections": [],
            "collapsed_projects": [],
            "project_order": [],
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
fn an_order_for_the_sidebar_that_a_newer_build_chose_reads_as_last_active_and_the_rest_still_reads() {
    let (_dir, file) = file();
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, r#"{"always_expand_thinking": true, "sidebar_sort": "by_colour"}"#).unwrap();

    let settings = file.read();

    assert!(settings.always_expand_thinking);
    assert_eq!(settings.sidebar_sort, Sort::LastActive);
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
