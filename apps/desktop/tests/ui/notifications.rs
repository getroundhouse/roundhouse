#![cfg(test)]

use gpui_kit::{SharedString, SystemNotification, SystemNotificationResponse, TestAppContext};
use protocol::client::sessions::SessionMarkRead;
use protocol::model::{Seq, SessionId, SessionStatus, Title, WorkspaceId};
use test_hub::{Asked, TestHub};

use crate::settings::open_settings;
use crate::support::Ui;

fn told_of(ui: &mut Ui<'_>, workspace: &WorkspaceId) -> Vec<SystemNotification> {
    let name = ui.view().records().workspace(workspace).unwrap().label().to_string();
    ui.cx.shown_system_notifications().into_iter().filter(|note| note.title == name).collect()
}

fn sounds_played(ui: &mut Ui<'_>) -> Vec<String> {
    ui.cx.read(desktop::sounds_played)
}

#[gpui_kit::test]
fn a_reply_elsewhere_or_behind_another_app_is_told_of_with_a_sound_and_one_in_the_chat_being_read_isnt(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui, _asked, elsewhere, chat, _) = open_with_two_chats_elsewhere(cx);
    let showing = ui.view().selected().cloned().unwrap();
    let showing_chat = ui.active_chat();

    finished_reply(&hub, &chat, "say:while you were away");
    ui.wait("a notification", |ui| !told_of(ui, &elsewhere).is_empty());
    finished_reply(&hub, &showing_chat, "say:right here");
    ui.frame();

    let notes = told_of(&mut ui, &elsewhere);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].body.starts_with("Finished"), "says why: {}", notes[0].body);
    assert!(told_of(&mut ui, &showing).is_empty(), "the chat being read isn't told of");
    assert_eq!(sounds_played(&mut ui), ["Chime"]);

    ui.send_to_back();
    finished_reply(&hub, &showing_chat, "say:while you were in another app");

    ui.wait("with another app in front, a notification of the chat showing", |ui| !told_of(ui, &showing).is_empty());
}

fn told_of_saying(ui: &mut Ui<'_>, workspace: &WorkspaceId, said: &str) -> SystemNotification {
    ui.wait("the notification", |ui| told_of(ui, workspace).iter().any(|note| note.body.contains(said)));
    told_of(ui, workspace).into_iter().find(|note| note.body.contains(said)).unwrap()
}

fn taken_back(ui: &mut Ui<'_>, note: &SystemNotification) -> bool {
    ui.cx.dismissed_system_notifications().contains(&note.tag)
}

#[gpui_kit::test]
fn clicking_a_notification_shows_its_chat_and_reads_no_other_on_the_way(cx: &mut TestAppContext) {
    let (hub, mut ui, asked, elsewhere, showing_there, clicked) = open_with_two_chats_elsewhere(cx);
    finished_reply(&hub, &showing_there, "say:for the chat showing there");
    finished_reply(&hub, &clicked, "say:for the chat clicked");
    told_of_saying(&mut ui, &elsewhere, "showing there");
    let note = told_of_saying(&mut ui, &elsewhere, "clicked");

    ui.cx.simulate_system_notification_response(SystemNotificationResponse { tag: note.tag, action_id: None });

    ui.wait("its workspace to show", |ui| ui.view().selected() == Some(&elsewhere));
    ui.wait("its chat to show", |ui| ui.active_chat() == clicked);
    ui.wait("the hub to be told it's read", |_| {
        asked.last_input::<(SessionMarkRead,)>("ReadMarks.mark_read").is_some_and(|(mark,)| mark.id == clicked)
    });
    assert_eq!(asked.count("ReadMarks.mark_read"), 1, "the chat showing there wasn't read");
}

/// The system keeps a notification after the app that posted it has gone, such as when an update restarts it, so its
/// tag, the chat's link, is all a later run has to go on.
#[gpui_kit::test]
fn clicking_a_notification_from_an_earlier_run_shows_its_chat(cx: &mut TestAppContext) {
    let (_hub, mut ui, _asked, elsewhere, _, clicked) = open_with_two_chats_elsewhere(cx);

    let tag = SharedString::from(format!("roundhouse://chat/{clicked}"));
    ui.cx.simulate_system_notification_response(SystemNotificationResponse { tag, action_id: None });

    ui.wait("its workspace to show", |ui| ui.view().selected() == Some(&elsewhere));
    ui.wait("its chat to show", |ui| ui.active_chat() == clicked);
}

fn dock_badge(ui: &mut Ui<'_>) -> usize {
    ui.cx.read(desktop::dock_badge)
}

#[gpui_kit::test]
fn reading_a_chat_takes_its_notification_back(cx: &mut TestAppContext) {
    let (hub, mut ui, asked, elsewhere, _, chat) = open_with_two_chats_elsewhere(cx);
    finished_reply(&hub, &chat, "say:read me");
    let finished = told_of_saying(&mut ui, &elsewhere, "Finished");
    assert_eq!(dock_badge(&mut ui), 1);

    ui.click(SharedString::from(format!("workspace-{elsewhere}")));

    ui.wait("its workspace to show", |ui| ui.view().selected() == Some(&elsewhere));
    ui.wait("the hub to be told it's read", |_| {
        asked.last_input::<(SessionMarkRead,)>("ReadMarks.mark_read").is_some_and(|(mark,)| mark.id == chat)
    });
    ui.wait("the notification to go", |ui| taken_back(ui, &finished));
    ui.wait("its workspace to go off the Dock's badge", |ui| dock_badge(ui) == 0);
}

#[gpui_kit::test]
fn showing_a_chat_that_waits_on_you_takes_its_notification_back(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let reading = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let asking = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.bring_to_front();
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    // Each shown once, so showing it again has nothing to ask of the hub.
    ui.show_chat(&asking);
    ui.show_chat(&reading);
    hub.update_session(&asking, |s| s.status = SessionStatus::WaitingApproval);
    let note = told_of_saying(&mut ui, &workspace, "Waiting on you");

    assert_eq!(dock_badge(&mut ui), 1);

    ui.show_chat(&asking);

    ui.wait("the notification to go", |ui| taken_back(ui, &note));
    assert_eq!(dock_badge(&mut ui), 1, "showing it doesn't answer it");
}

fn open_with_two_chats_elsewhere(
    cx: &mut TestAppContext,
) -> (TestHub, Ui<'_>, Asked, WorkspaceId, SessionId, SessionId) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let project = hub.project("signals");
    let elsewhere = hub.workspace(&project, "ledger");
    let first = hub.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let second = hub.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let showing = hub.workspace(&project, "points");
    hub.chat(&showing, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.bring_to_front();
    ui.wait("the other workspace to show", |ui| ui.view().selected() == Some(&showing) && ui.transcript().is_some());
    (hub, ui, asked, elsewhere, first, second)
}

fn finished_reply(hub: &TestHub, chat: &SessionId, title: &str) {
    hub.update_session(chat, |session| {
        let next = Seq::new(session.reply_seq.get() + 1);
        session.reply_seq = next;
        session.last_seq = session.last_seq.max(next);
        session.title = Title::tidied(title);
    });
}

/// The app's clock stands still in a test until it's moved.
#[gpui_kit::test]
fn chats_that_need_you_within_two_seconds_sound_once_and_later_sound_again(cx: &mut TestAppContext) {
    let (hub, mut ui, _asked, elsewhere, first, second) = open_with_two_chats_elsewhere(cx);
    finished_reply(&hub, &first, "say:one");
    told_of_saying(&mut ui, &elsewhere, "one");
    finished_reply(&hub, &second, "say:two");
    told_of_saying(&mut ui, &elsewhere, "two");
    assert_eq!(sounds_played(&mut ui), ["Chime"]);

    ui.cx.executor().advance_clock(desktop::app::SOUNDS_APART);
    finished_reply(&hub, &first, "say:again");

    ui.wait("it to sound again", |ui| sounds_played(ui) == ["Chime", "Chime"]);
}

#[gpui_kit::test]
fn turned_off_nothing_is_told_of_and_the_sound_still_plays(cx: &mut TestAppContext) {
    let (hub, mut ui, _asked, elsewhere, chat, _) = open_with_two_chats_elsewhere(cx);
    open_settings(&mut ui);
    ui.click("settings-page-notifications");
    ui.click_label("Notify when an agent needs you");

    finished_reply(&hub, &chat, "say:quietly");

    ui.wait("the sound", |ui| !sounds_played(ui).is_empty());
    assert!(told_of(&mut ui, &elsewhere).is_empty());
}

#[gpui_kit::test]
fn choosing_a_sound_plays_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-notifications");

    ui.click("settings-sound");
    ui.click_menu_item("Chime");

    ui.wait("it to play", |ui| sounds_played(ui) == ["Chime"]);
}
