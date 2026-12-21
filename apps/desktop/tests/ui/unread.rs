#![cfg(test)]

use client_core::Connection;
use desktop::app::Linking;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::client::sessions::{SessionMarkRead, SessionMarkUnread};
use protocol::model::{CommitId, GitDiff, Seq, SessionId, SessionStatus, WorkspaceId};
use test_hub::{Asked, TestHub};

use crate::support::{TestDaemon, Ui, one_chat, open_on_the_chat};

fn row_unread(ui: &Ui, workspace: &WorkspaceId) -> bool {
    ui.cx.read_entity(&ui.view, |view, cx| !view.unread_chats(workspace, cx).is_empty())
}

fn tab_unread(ui: &Ui, chat: &SessionId) -> bool {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, |p, _| p.sessions().iter().any(|s| &s.id == chat && p.shows_unread(s)))
}

fn reply(hub: &TestHub, chat: &SessionId, seq: u64) {
    hub.update_session(chat, |s| {
        s.reply_seq = Seq::new(seq);
        s.last_seq = Seq::new(seq);
    });
}

fn last_mark_read(asked: &Asked) -> Option<(SessionId, Seq)> {
    let (mark,): (SessionMarkRead,) = asked.last_input("ReadMarks.mark_read")?;
    Some((mark.id, mark.through_seq))
}

fn last_mark_unread(asked: &Asked) -> Option<SessionId> {
    let (mark,): (SessionMarkUnread,) = asked.last_input("ReadMarks.mark_unread")?;
    Some(mark.id)
}

fn read_at_the_hub(client: &Connection, chat: &SessionId) -> bool {
    let session = test_hub::listed_session(client, chat);
    session.has_reply() && !session.unread()
}

fn unread_at_the_hub(client: &Connection, chat: &SessionId) -> bool {
    test_hub::listed_session(client, chat).unread()
}

fn open_with_a_workspace<'a>(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> (Ui<'a>, WorkspaceId, SessionId) {
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, daemon);
    ui.bring_to_front();
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let workspace = ui.new_workspace();
    let chat = ui.active_chat();
    (ui, workspace, chat)
}

/// The menu offers what the app has of the chat, so it's opened once the app has it read.
fn mark_unread_from_its_tab(ui: &mut Ui, workspace: &WorkspaceId, chat: &SessionId) {
    ui.wait("the app to have it read", |ui| !tab_unread(ui, chat));
    ui.right_click(SharedString::from(format!("chat-{chat}")));
    ui.click(ElementId::Integer(0));
    ui.wait("its tab and row to say so", |ui| tab_unread(ui, chat) && row_unread(ui, workspace));
}

#[derive(Clone, Copy, Debug)]
enum Away {
    InAnotherApp,
    InSettings,
    OnHome,
    InTheFileTab,
    InAnotherWorkspace,
}

impl Away {
    fn go(self, ui: &mut Ui, other: &WorkspaceId) -> Option<WorkspaceId> {
        match self {
            Away::InAnotherApp => ui.send_to_back(),
            Away::InSettings => {
                ui.press("secondary-,");
                ui.wait("Settings", |ui| ui.has("settings-back"));
            }
            Away::OnHome => {
                ui.click("home");
                ui.wait("Home", |ui| ui.has("home-page"));
            }
            Away::InTheFileTab => {
                let diff = ui.open_changes();
                ui.open_diff_of(&diff, "a.txt");
            }
            Away::InAnotherWorkspace => {
                ui.click(SharedString::from(format!("workspace-{other}")));
                ui.wait("the other workspace", |ui| ui.view().selected() == Some(other));
                return Some(other.clone());
            }
        }
        None
    }

    fn come_back(self, ui: &mut Ui, workspace: &WorkspaceId, chat: &SessionId) {
        match self {
            Away::InAnotherApp => ui.bring_to_front(),
            Away::InSettings => ui.press("escape"),
            Away::OnHome => ui.click(SharedString::from(format!("home-{workspace}"))),
            Away::InTheFileTab => ui.click(SharedString::from(format!("chat-{chat}"))),
            Away::InAnotherWorkspace => {
                ui.click(SharedString::from(format!("workspace-{workspace}")));
                ui.wait("it to show", |ui| ui.view().selected() == Some(workspace));
            }
        }
    }
}

#[gpui_kit::test]
fn a_reply_in_the_chat_showing_is_read_as_it_comes(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let workspace = hub.workspaces()[0].id.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.bring_to_front();

    reply(&hub, &chat, 2);

    ui.wait("the hub to be told it's read", |_| last_mark_read(&asked) == Some((chat.clone(), Seq::new(2))));
    ui.wait("the app to have it read", |ui| !row_unread(ui, &workspace) && !tab_unread(ui, &chat));
}

#[gpui_kit::test]
fn a_reply_while_its_chat_isnt_in_front_is_unread_until_you_come_back_to_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let repo = hub.project("signals");
    let other = hub.workspace(&repo, "points");
    hub.chat(&other, SessionStatus::Idle, Vec::new());
    let workspace = hub.workspace(&repo, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let patch =
        "diff --git a/a.txt b/a.txt\nnew file mode 100644\n--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n";
    hub.set_diff(&workspace, GitDiff { base_commit: CommitId::from("base"), patch: patch.into(), truncated: false });
    let mut ui = Ui::open_on(cx, &hub);
    ui.bring_to_front();
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace) && ui.transcript().is_some());

    for (step, away) in
        [Away::InAnotherApp, Away::InSettings, Away::OnHome, Away::InTheFileTab, Away::InAnotherWorkspace]
            .into_iter()
            .enumerate()
    {
        let seq = (step as u64 + 1) * 2;
        let marks_before = asked.count("ReadMarks.mark_read");
        let instead = away.go(&mut ui, &other);

        reply(&hub, &chat, seq);

        // Another workspace shows its own tabs, so only the row can say so.
        let said = |ui: &mut Ui| row_unread(ui, &workspace) && (instead.is_some() || tab_unread(ui, &chat));
        ui.wait(&format!("{away:?}: its tab and row to say so"), said);
        assert_eq!(asked.count("ReadMarks.mark_read"), marks_before, "{away:?}: not read while away");
        if let Some(showing) = &instead {
            assert!(!row_unread(&ui, showing), "{away:?}: the workspace showing has nothing unread");
        }
        away.come_back(&mut ui, &workspace, &chat);
        ui.wait(&format!("{away:?}: the hub to be told it's read"), |_| {
            last_mark_read(&asked) == Some((chat.clone(), Seq::new(seq)))
        });
        let gone = |ui: &mut Ui| !tab_unread(ui, &chat) && !row_unread(ui, &workspace);
        ui.wait(&format!("{away:?}: the marks to go"), gone);
    }
}

#[gpui_kit::test]
fn a_chat_marked_unread_stays_so_until_its_shown_again_even_across_a_hub_restart(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let (mut ui, workspace, chat) = open_with_a_workspace(cx, &daemon);
    let client = daemon.client();
    ui.paste_text("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&client, &chat));

    mark_unread_from_its_tab(&mut ui, &workspace, &chat);

    assert!(unread_at_the_hub(&client, &chat));
    for _ in 0..20 {
        ui.frame();
    }
    assert!(unread_at_the_hub(&client, &chat), "showing it still doesn't read it");

    let pid = client.hub_status().unwrap().pid;
    drop(client);
    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    ui.wait_for_new_hub(&daemon, pid);
    for _ in 0..50 {
        ui.frame();
    }

    let client = daemon.client();
    assert!(unread_at_the_hub(&client, &chat), "a hub restart doesn't read it");
    assert!(tab_unread(&ui, &chat) && row_unread(&ui, &workspace));
    // Going elsewhere and coming back still reads it, so it isn't unread only because nothing is read since.
    let other = ui.new_chat();
    ui.show_chat(&chat);
    assert_ne!(other, chat);
    ui.wait("the hub to have it read", |_| read_at_the_hub(&client, &chat));
}

#[gpui_kit::test]
fn a_chat_marked_unread_stays_so_when_the_hub_is_lost_and_found_again(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    // The hub is started first, so the app finds it, and can't start a hub once it goes.
    let client = daemon.client();
    let real = daemon.without_a_daemon();
    let (mut ui, workspace, chat) = open_with_a_workspace(cx, &daemon);
    ui.paste_text("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&client, &chat));
    mark_unread_from_its_tab(&mut ui, &workspace, &chat);

    drop(client);
    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    ui.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    let client = local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the hub to be back", |ui| matches!(ui.view().linking(), Linking::Ready));
    for _ in 0..50 {
        ui.frame();
    }

    assert!(unread_at_the_hub(&client, &chat), "finding the hub again doesn't read it");
    ui.new_chat();
    ui.show_chat(&chat);
    ui.wait("the hub to have it read", |_| read_at_the_hub(&client, &chat));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShownAgain {
    FromAnotherChat,
    ByGoingAwayAndBack,
}

/// Shown again before anything else runs, so the app is surely still connecting, and has no hub to mark it read on.
#[gpui_kit::test]
fn a_chat_marked_unread_and_shown_again_while_the_hub_restarts_is_read_once_its_back(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let (mut ui, _, first) = open_with_a_workspace(cx, &daemon);
    let mut client = daemon.client();
    let later = ui.new_chat();
    ui.paste_text("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&client, &later));

    for shown in [ShownAgain::FromAnotherChat, ShownAgain::ByGoingAwayAndBack] {
        // The menu offers what the app has of the chat, which comes after the hub has it read.
        ui.wait(&format!("{shown:?}: the app to have it read"), |ui| !tab_unread(ui, &later));
        ui.right_click(SharedString::from(format!("chat-{later}")));
        ui.click(ElementId::Integer(0));
        let unread = |ui: &mut Ui| unread_at_the_hub(&client, &later) && tab_unread(ui, &later);
        ui.wait(&format!("{shown:?}: it to be unread, and its tab to say so"), unread);
        if shown == ShownAgain::FromAnotherChat {
            ui.show_chat(&first);
        }
        let (pane, pid) = (ui.pane().unwrap(), client.hub_status().unwrap().pid);

        ui.cx.update(|cx| ui.view.update(cx, |view, cx| view.restart_hub(pid, cx)));
        ui.cx.update(|cx| {
            pane.update(cx, |p, cx| {
                if shown == ShownAgain::ByGoingAwayAndBack {
                    p.activate(first.clone(), cx);
                }
                p.activate(later.clone(), cx);
            });
        });

        assert!(matches!(ui.view().linking(), Linking::Connecting), "{shown:?}: still connecting");
        assert!(tab_unread(&ui, &later), "{shown:?}: nothing is read without a hub");
        ui.wait_for_new_hub(&daemon, pid);
        client = daemon.client();
        ui.wait(&format!("{shown:?}: the hub to have it read"), |_| read_at_the_hub(&client, &later));
    }
}

#[gpui_kit::test]
fn the_sidebars_menu_marks_a_workspace_without_showing_it_as_it_offered_when_it_opened(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let repo = hub.project("signals");
    let elsewhere = hub.workspace(&repo, "ledger");
    let chat = hub.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let other = hub.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let showing = hub.workspace(&repo, "points");
    hub.chat(&showing, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.bring_to_front();
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&showing));
    reply(&hub, &chat, 2);
    ui.wait("its row to say so", |ui| row_unread(ui, &elsewhere));
    let menu = SharedString::from(format!("workspace-{elsewhere}"));

    ui.right_click(menu.clone());
    reply(&hub, &chat, 4);
    ui.wait("Mark as read: the second reply", |ui| {
        ui.view().records().session(&chat).is_some_and(|s| s.reply_seq == Seq::new(4))
    });
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as read: only the first reply to be read", |_| {
        last_mark_read(&asked) == Some((chat.clone(), Seq::new(2)))
    });
    ui.wait("Mark as read: the app to have the first reply read", |ui| {
        ui.view().records().session(&chat).is_some_and(|s| s.read_seq == Seq::new(2))
    });

    ui.right_click(menu.clone());
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as read again: the hub to be told it's read", |_| {
        last_mark_read(&asked) == Some((chat.clone(), Seq::new(4)))
    });
    ui.wait("Mark as read again: the mark to go", |ui| !row_unread(ui, &elsewhere));
    assert_ne!(ui.view().selected(), Some(&elsewhere), "Mark as read again: it doesn't show the workspace");

    let reads_before = asked.count("ReadMarks.mark_read");
    ui.right_click(menu);
    reply(&hub, &other, 2);
    ui.wait("Mark as unread: the other chat to be unread", |ui| row_unread(ui, &elsewhere));
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as unread: the read chat to be unread again", |_| last_mark_unread(&asked) == Some(chat.clone()));
    assert_eq!(asked.count("ReadMarks.mark_read"), reads_before, "Mark as unread: the reply nobody has seen was read");
}

#[gpui_kit::test]
fn the_key_marks_the_workspace_showing_unread_and_read_again(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let workspace = hub.workspaces()[0].id.clone();
    hub.update_session(&chat, |s| {
        s.reply_seq = Seq::new(2);
        s.read_seq = Seq::new(2);
        s.last_seq = Seq::new(2);
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.bring_to_front();
    assert!(!row_unread(&ui, &workspace));

    ui.press("secondary-shift-u");

    ui.wait("the hub to be told it's unread", |_| last_mark_unread(&asked) == Some(chat.clone()));
    ui.wait("it to be unread", |ui| row_unread(ui, &workspace));

    ui.press("secondary-shift-u");

    ui.wait("the hub to be told it's read again", |_| last_mark_read(&asked) == Some((chat.clone(), Seq::new(2))));
    ui.wait("it to be read again", |ui| !row_unread(ui, &workspace));
}
