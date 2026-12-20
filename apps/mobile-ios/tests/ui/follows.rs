#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::model::SessionStatus;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

#[gpui_kit::test]
fn the_extra_count_opens_the_follows_on_a_phone_and_a_chip_opens_its_pr(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let repo = hub.link_to_github(&workspace.project_id);
    let chat = hub.chat(
        &workspace.id,
        SessionStatus::Idle,
        spec_screens::chats::answered("Watch the PRs.", "I'm following them."),
    );
    for (follow, read, reference) in spec_screens::follow_chats::several(&chat, &workspace.id, &repo, 5, Some(1244)) {
        hub.add_wait(&follow);
        hub.observe(protocol::fixtures::observed::wait_read(chat.clone(), follow.id, read));
        hub.add_reference(reference);
    }
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let stop = "follow-stop/follow-1241";
    phone.wait("the extra count", |phone| phone.has("more-follows"));
    phone.tap("more-follows");
    phone.wait("the first follow", |phone| phone.has(stop));
    phone.tap(stop);
    phone.wait("the remaining follows", |phone| !phone.has(stop) && phone.has("follow-stop/follow-1242"));
    let chip = "reference/#1242/follow/follow-1242";
    phone.wait("the second chip", |phone| phone.has(chip));
    phone.tap(chip);
    assert_eq!(phone.cx.opened_url(), Some(format!("https://github.com/{repo}/pull/1242")));
}

#[gpui_kit::test]
fn workspace_start_news_opens_the_receiving_chat_on_a_phone(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = a_workspace(&hub);
    let (_, receiver) = test_hub::starts::delivered(&hub, &source.id);
    let workspace = hub.session(&receiver).unwrap().workspace_id;
    hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    let link = "news-subject/prompt/follow:parser:1";
    phone.wait("the prompt’s destination", |phone| phone.has(link));
    phone.tap(link);
    phone.wait("the receiving chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}

#[gpui_kit::test]
fn a_workspace_start_whose_chat_was_closed_can_reopen_it_on_a_phone(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let source = a_workspace(&hub);
    let (_, receiver) = test_hub::starts::closed(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    let link = "news-subject/prompt/follow:parser:1";
    phone.wait("the closed chat’s chip", |phone| phone.has(link));
    phone.tap(link);
    phone.wait("the reopened chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
    assert!(hub.session(&receiver).unwrap().is_open());
}

#[gpui_kit::test]
fn the_workspace_and_sender_chips_take_a_phone_to_the_new_chat_and_back(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = a_workspace(&hub);
    let (caller, target) = test_hub::starts::starting(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    hub.update_workspace(&target, |w| w.setup = protocol::model::SetupStatus::Succeeded);
    let brief = protocol::event::EventBody::UserPrompt {
        client_msg_id: Some("brief".into()),
        prompt: protocol::prompt::Prompt::new("Fix the JSON parser so it accepts an empty array."),
        from: protocol::prompt::PromptFrom::Session { session: caller.clone() },
    };
    let receiver = hub.chat(&target, SessionStatus::Idle, protocol::fixtures::events::first_turn(brief, []));
    phone.tap_starting("started-workspace/");
    phone.wait("the chat in the new workspace", |phone| phone.chat_shown().as_ref() == Some(&receiver));

    hub.chat(&source.id, SessionStatus::Idle, Vec::new());
    phone.tap_starting("sender/");
    phone.wait("the sending chat, even with a newer one beside it", |phone| {
        phone.chat_shown().as_ref() == Some(&caller)
    });
}

#[gpui_kit::test]
fn a_started_chats_chip_selects_it_in_the_same_workspace_on_a_phone(cx: &mut TestAppContext) {
    let hub = test_hub::starts::with_reviewer();
    let source = a_workspace(&hub);
    let (caller, receiver) = test_hub::starts::reviewing(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    phone.wait("the calling chat", |phone| phone.chat_shown().as_ref() == Some(&caller));
    phone.tap_starting("started-chat/");
    phone.wait("the receiving chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}

#[gpui_kit::test]
fn a_message_opens_its_chat_in_another_workspace_on_a_phone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = a_workspace(&hub);
    let (caller, receiver) = test_hub::starts::messaging(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    phone.wait("the calling chat", |phone| phone.chat_shown().as_ref() == Some(&caller));
    phone.tap_starting("message-chat/");
    phone.wait("the receiving chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}

#[gpui_kit::test]
fn a_change_opens_its_chat_on_a_phone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = a_workspace(&hub);
    let (caller, receiver) = test_hub::starts::changing_chats(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    phone.wait("the calling chat", |phone| phone.chat_shown().as_ref() == Some(&caller));
    phone.tap_starting("changed-chat/");
    phone.wait("the changed chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}

#[gpui_kit::test]
fn a_restore_opens_its_workspace_on_a_phone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = a_workspace(&hub);
    let (caller, workspace) = test_hub::starts::changing_workspaces(&hub, &source.id);
    let receiver = hub.chat(&workspace, SessionStatus::Idle, vec![]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    phone.wait("the calling chat", |phone| phone.chat_shown().as_ref() == Some(&caller));
    phone.tap_starting("restored-workspace/");
    phone.wait("the restored workspace", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}
