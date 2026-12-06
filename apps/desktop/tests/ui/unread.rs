#![cfg(test)]

use client_core::fake_hub::{Asked, World};
use desktop::app::Linking;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::model::{CommitId, GitDiff, Record, Rev, Seq, Session, SessionId, SessionStatus, WorkspaceId};

use crate::support::{Stack, Ui, one_chat, open_on_the_chat, open_on_the_world};

fn row_unread(ui: &Ui, workspace: &WorkspaceId) -> bool {
    ui.cx.read_entity(&ui.view, |view, cx| !view.unread_chats(workspace, cx).is_empty())
}

fn tab_unread(ui: &Ui, chat: &SessionId) -> bool {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, |p, _| p.sessions().iter().any(|s| &s.id == chat && p.shows_unread(s)))
}

fn update_session(ui: &mut Ui<'_>, chat: &SessionId, edit: impl FnOnce(&mut Session)) {
    let mut session = ui.view().records().session(chat).unwrap().clone();
    edit(&mut session);
    session.rev = Rev::new(session.rev.get() + 1);
    ui.view().feed().unwrap().take_record(Record::Session(session));
}

fn last_mark_read(asked: &Asked) -> Option<(String, u64)> {
    let args = asked.last("session_mark_read")?;
    Some((args.get("id")?.as_str()?.to_string(), args.get("through_seq")?.as_u64()?))
}

fn last_mark_unread(asked: &Asked) -> Option<String> {
    asked.last("session_mark_unread")?.get("id")?.as_str().map(str::to_string)
}

fn read_at_the_hub(stack: &Stack, chat: &SessionId) -> bool {
    let session = stack.client().session_get(chat).unwrap();
    session.has_reply() && !session.unread()
}

fn unread_at_the_hub(stack: &Stack, chat: &SessionId) -> bool {
    stack.client().session_get(chat).unwrap().unread()
}

fn open_with_a_workspace<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> (Ui<'a>, WorkspaceId, SessionId) {
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    let mut ui = Ui::open(cx, stack);
    ui.bring_to_front();
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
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

#[spec_link::spec("sidebar/unread.md", "a-reply-is-read-once-its-chat-is-showing-in-the-window-in-front")]
#[gpui_kit::test]
fn a_reply_in_the_chat_showing_is_read_as_it_comes(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = world.asked.clone();
    let workspace = world.workspaces[0].id.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.bring_to_front();

    update_session(&mut ui, &chat, |s| s.reply_seq = Seq::new(2));

    ui.wait("the hub to be told it's read", |_| last_mark_read(&asked) == Some((chat.to_string(), 2)));
    update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(2));
    ui.wait("the app to have it read", |ui| !row_unread(ui, &workspace) && !tab_unread(ui, &chat));
}

#[spec_link::spec(
    "home.md",
    "home-at-the-top-of-the-sidebar-shows-every-workspace-in-one-list-in-the-main-pane-beside-the-sidebar"
)]
#[spec_link::spec("sidebar/unread.md", "a-reply-is-read-once-its-chat-is-showing-in-the-window-in-front")]
#[spec_link::spec(
    "sidebar/unread.md",
    "a-chat-that-needs-a-look-has-its-title-at-full-brightness-in-its-tab-and-its-workspace-s-name-is-at-full-brightness-in-the-sidebar"
)]
#[gpui_kit::test]
fn a_reply_while_its_chat_isnt_in_front_is_unread_until_you_come_back_to_it(cx: &mut TestAppContext) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let other = world.workspace(&repo, "points");
    world.chat(&other, SessionStatus::Idle, Vec::new());
    let workspace = world.workspace(&repo, "ledger");
    let chat = world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let patch =
        "diff --git a/a.txt b/a.txt\nnew file mode 100644\n--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n";
    world.diffs.insert(
        workspace.clone(),
        GitDiff { base_commit: CommitId::from("base"), patch: patch.into(), truncated: false },
    );
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.bring_to_front();
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace) && ui.transcript().is_some());

    for (step, away) in
        [Away::InAnotherApp, Away::InSettings, Away::OnHome, Away::InTheFileTab, Away::InAnotherWorkspace]
            .into_iter()
            .enumerate()
    {
        let seq = (step as u64 + 1) * 2;
        let marks_before = asked.count("session_mark_read");
        let instead = away.go(&mut ui, &other);

        update_session(&mut ui, &chat, |s| s.reply_seq = Seq::new(seq));

        // Another workspace shows its own tabs, so only the row can say so.
        let said = |ui: &mut Ui| row_unread(ui, &workspace) && (instead.is_some() || tab_unread(ui, &chat));
        ui.wait(&format!("{away:?}: its tab and row to say so"), said);
        assert_eq!(asked.count("session_mark_read"), marks_before, "{away:?}: not read while away");
        if let Some(showing) = &instead {
            assert!(!row_unread(&ui, showing), "{away:?}: the workspace showing has nothing unread");
        }
        away.come_back(&mut ui, &workspace, &chat);
        ui.wait(&format!("{away:?}: the hub to be told it's read"), |_| {
            last_mark_read(&asked) == Some((chat.to_string(), seq))
        });
        update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(seq));
        let gone = |ui: &mut Ui| !tab_unread(ui, &chat) && !row_unread(ui, &workspace);
        ui.wait(&format!("{away:?}: the marks to go"), gone);
    }
}

#[spec_link::spec(
    "sidebar/unread.md",
    "right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again"
)]
#[spec_link::spec("sidebar/unread.md", "a-reply-is-read-once-its-chat-is-showing-in-the-window-in-front")]
#[gpui_kit::test]
fn a_chat_marked_unread_stays_so_until_its_shown_again_even_across_a_hub_restart(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let (mut ui, workspace, chat) = open_with_a_workspace(cx, &stack);
    ui.input("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&stack, &chat));

    mark_unread_from_its_tab(&mut ui, &workspace, &chat);

    assert!(unread_at_the_hub(&stack, &chat));
    for _ in 0..20 {
        ui.frame();
    }
    assert!(unread_at_the_hub(&stack, &chat), "showing it still doesn't read it");

    let pid = stack.client().hub_status().unwrap().pid;
    local_hub::stop_hub(&stack.hub.paths).unwrap();
    ui.wait_for_new_hub(&stack, pid);
    for _ in 0..50 {
        ui.frame();
    }

    assert!(unread_at_the_hub(&stack, &chat), "a hub restart doesn't read it");
    assert!(tab_unread(&ui, &chat) && row_unread(&ui, &workspace));
    // Going elsewhere and coming back still reads it, so it isn't unread only because nothing is read since.
    let other = ui.new_chat();
    ui.show_chat(&chat);
    assert_ne!(other, chat);
    ui.wait("the hub to have it read", |_| read_at_the_hub(&stack, &chat));
}

#[spec_link::spec(
    "sidebar/unread.md",
    "right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again"
)]
#[gpui_kit::test]
fn a_chat_marked_unread_stays_so_when_the_hub_is_lost_and_found_again(cx: &mut TestAppContext) {
    let mut stack = Stack::new();
    // The hub is started first, so the app finds it, and can't start a hub once it goes.
    stack.client();
    let daemon = stack.without_a_daemon();
    let (mut ui, workspace, chat) = open_with_a_workspace(cx, &stack);
    ui.input("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&stack, &chat));
    mark_unread_from_its_tab(&mut ui, &workspace, &chat);

    local_hub::stop_hub(&stack.hub.paths).unwrap();
    ui.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    local_hub::connect_or_start(&stack.hub.paths, &daemon, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the hub to be back", |ui| matches!(ui.view().linking(), Linking::Ready));
    for _ in 0..50 {
        ui.frame();
    }

    assert!(unread_at_the_hub(&stack, &chat), "finding the hub again doesn't read it");
    ui.new_chat();
    ui.show_chat(&chat);
    ui.wait("the hub to have it read", |_| read_at_the_hub(&stack, &chat));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShownAgain {
    FromAnotherChat,
    ByGoingAwayAndBack,
}

/// Shown again before anything else runs, so the app is surely still connecting, and has no hub to mark it read on.
#[spec_link::spec(
    "sidebar/unread.md",
    "right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again"
)]
#[gpui_kit::test]
fn a_chat_marked_unread_and_shown_again_while_the_hub_restarts_is_read_once_its_back(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let (mut ui, _, first) = open_with_a_workspace(cx, &stack);
    let later = ui.new_chat();
    ui.input("say:read this later");
    ui.press("enter");
    ui.wait("the hub to have it read", |_| read_at_the_hub(&stack, &later));

    for shown in [ShownAgain::FromAnotherChat, ShownAgain::ByGoingAwayAndBack] {
        // The menu offers what the app has of the chat, which comes after the hub has it read.
        ui.wait(&format!("{shown:?}: the app to have it read"), |ui| !tab_unread(ui, &later));
        ui.right_click(SharedString::from(format!("chat-{later}")));
        ui.click(ElementId::Integer(0));
        let unread = |ui: &mut Ui| unread_at_the_hub(&stack, &later) && tab_unread(ui, &later);
        ui.wait(&format!("{shown:?}: it to be unread, and its tab to say so"), unread);
        if shown == ShownAgain::FromAnotherChat {
            ui.show_chat(&first);
        }
        let (pane, pid) = (ui.pane().unwrap(), stack.client().hub_status().unwrap().pid);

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
        ui.wait_for_new_hub(&stack, pid);
        ui.wait(&format!("{shown:?}: the hub to have it read"), |_| read_at_the_hub(&stack, &later));
    }
}

#[spec_link::spec(
    "sidebar/unread.md",
    "right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again"
)]
#[gpui_kit::test]
fn the_sidebars_menu_marks_a_workspace_without_showing_it_as_it_offered_when_it_opened(cx: &mut TestAppContext) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let elsewhere = world.workspace(&repo, "ledger");
    let chat = world.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let other = world.chat(&elsewhere, SessionStatus::Idle, Vec::new());
    let showing = world.workspace(&repo, "points");
    world.chat(&showing, SessionStatus::Idle, Vec::new());
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.bring_to_front();
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&showing));
    update_session(&mut ui, &chat, |s| s.reply_seq = Seq::new(2));
    ui.wait("its row to say so", |ui| row_unread(ui, &elsewhere));
    let menu = SharedString::from(format!("workspace-{elsewhere}"));

    ui.right_click(menu.clone());
    update_session(&mut ui, &chat, |s| s.reply_seq = Seq::new(4));
    ui.wait("Mark as read: the second reply", |ui| {
        ui.view().records().session(&chat).is_some_and(|s| s.reply_seq == Seq::new(4))
    });
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as read: only the first reply to be read", |_| last_mark_read(&asked) == Some((chat.to_string(), 2)));
    update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(2));

    ui.right_click(menu.clone());
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as read again: the hub to be told it's read", |_| {
        last_mark_read(&asked) == Some((chat.to_string(), 4))
    });
    update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(4));
    ui.wait("Mark as read again: the mark to go", |ui| !row_unread(ui, &elsewhere));
    assert_ne!(ui.view().selected(), Some(&elsewhere), "Mark as read again: it doesn't show the workspace");

    let reads_before = asked.count("session_mark_read");
    ui.right_click(menu);
    update_session(&mut ui, &other, |s| s.reply_seq = Seq::new(2));
    ui.wait("Mark as unread: the other chat to be unread", |ui| row_unread(ui, &elsewhere));
    ui.click(ElementId::Integer(0));

    ui.wait("Mark as unread: the read chat to be unread again", |_| last_mark_unread(&asked) == Some(chat.to_string()));
    assert_eq!(asked.count("session_mark_read"), reads_before, "Mark as unread: the reply nobody has seen was read");
}

#[spec_link::spec("sidebar/unread.md", "cmd-shift-u-marks-the-workspace-showing-read-or-unread-again")]
#[gpui_kit::test]
fn the_key_marks_the_workspace_showing_unread_and_read_again(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = world.asked.clone();
    let workspace = world.workspaces[0].id.clone();
    world.sessions[0].reply_seq = Seq::new(2);
    world.sessions[0].read_seq = Seq::new(2);
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.bring_to_front();
    assert!(!row_unread(&ui, &workspace));

    ui.press("secondary-shift-u");

    ui.wait("the hub to be told it's unread", |_| last_mark_unread(&asked) == Some(chat.to_string()));
    update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(0));
    ui.wait("it to be unread", |ui| row_unread(ui, &workspace));

    ui.press("secondary-shift-u");

    ui.wait("the hub to be told it's read again", |_| last_mark_read(&asked) == Some((chat.to_string(), 2)));
    update_session(&mut ui, &chat, |s| s.read_seq = Seq::new(2));
    ui.wait("it to be read again", |ui| !row_unread(ui, &workspace));
}

#[spec_link::spec(
    "sidebar/unread.md",
    "right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again"
)]
#[gpui_kit::test]
fn a_tabs_menu_marks_another_chat_read_without_showing_it(cx: &mut TestAppContext) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    let showing = world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let other = world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.bring_to_front();
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace));
    ui.activate_chat(&showing);
    update_session(&mut ui, &other, |s| s.reply_seq = Seq::new(2));
    ui.wait("the other chat's tab to say so", |ui| tab_unread(ui, &other));

    ui.right_click(SharedString::from(format!("chat-{other}")));
    ui.click(ElementId::Integer(0));

    ui.wait("the hub to be told it's read", |_| last_mark_read(&asked) == Some((other.to_string(), 2)));
    assert_eq!(ui.active_chat(), showing, "it doesn't show the chat it marks");
}
