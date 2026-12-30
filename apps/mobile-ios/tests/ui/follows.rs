#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::client::chats::ChatRefusal;
use protocol::model::Title;
use test_hub::{TestHub, Turn};

use crate::support::{Phone, a_workspace};

#[gpui_kit::test]
fn the_extra_count_opens_the_follows_on_a_phone_and_a_chip_opens_its_pr(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let repo = hub.link_to_github(&workspace.project_id);
    let chat =
        hub.chat(&workspace.id, Turn::Idle, spec_screens::chats::answered("Watch the PRs.", "I'm following them."));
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
fn a_closed_chat_opens_from_its_link_even_after_a_refusal_and_a_second_close(cx: &mut TestAppContext) {
    const REOPEN: &str = "Chats.reopen";
    let hub = TestHub::scripted();
    let source = a_workspace(&hub);
    let (_, receiver) = test_hub::starts::closed(&hub, &source.id);
    hub.set_title(&receiver, Title::tidied("Fix the parser"));
    let other = hub.chat(&hub.meta(&receiver).workspace_id, Turn::Idle, vec![]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    let refused = Err::<(), _>(ChatRefusal::Conflict("its agent is still stopping".into()));
    let refusal = hub.wire().hold_seven_replies(REOPEN, refused);
    let link = "news-subject/prompt/follow:parser:1";
    phone.wait("the closed chat’s chip", |phone| phone.has(link));
    phone.tap(link);
    phone.wait("the request", |_| refusal.held() == 1);
    refusal.let_go();
    phone.wait("the other chat, once it can't reopen", |phone| phone.chat_shown().as_ref() == Some(&other));
    phone.wait("why", |phone| phone.chat_says().is_some_and(|said| said.starts_with("Couldn't reopen the chat")));

    let reply = hub.wire().hold_seven_replies(REOPEN, Ok::<(), ChatRefusal>(()));
    phone.tap("chats");
    phone.tap("Fix the parser");
    phone.wait("the retry", |_| reply.held() == 1);
    reply.let_go();
    // The reply can come before the news, so the chat still says it's closed.
    phone.wait("the chat asked for", |phone| !phone.send_enabled());
    hub.close(&receiver, 0);
    phone.wait("the other chat, once it has closed again", Phone::send_enabled);
    assert_eq!(phone.chat_shown().as_ref(), Some(&other));
    assert_eq!(hub.asked().count(REOPEN), 2);

    phone.tap("back");
    phone.open_chat(&source);
    phone.wait("the closed chat’s chip", |phone| phone.has(link));
    phone.tap(link);
    phone.wait("the reopened chat", |phone| phone.chat_shown().as_ref() == Some(&receiver));
    assert!(hub.meta(&receiver).is_open());
}

#[gpui_kit::test]
fn the_workspace_and_sender_chips_take_a_phone_to_the_new_chat_and_back(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let source = a_workspace(&hub);
    let (caller, target) = test_hub::starts::starting(&hub, &source.id);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    test_hub::starts::setup_succeeded(&hub, &target);
    let brief = protocol::event::EventBody::UserPrompt {
        client_msg_id: Some("brief".into()),
        prompt: protocol::prompt::Prompt::new("Fix the JSON parser so it accepts an empty array."),
        from: protocol::prompt::PromptFrom::Chat { chat: caller.clone() },
    };
    let receiver = hub.chat(&target, Turn::Idle, protocol::fixtures::events::first_turn(brief, []));
    phone.tap_starting("started-workspace/");
    phone.wait("the chat in the new workspace", |phone| phone.chat_shown().as_ref() == Some(&receiver));

    hub.chat(&source.id, Turn::Idle, Vec::new());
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
    let receiver = hub.chat(&workspace, Turn::Idle, vec![]);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&source);
    phone.wait("the calling chat", |phone| phone.chat_shown().as_ref() == Some(&caller));
    phone.tap_starting("restored-workspace/");
    phone.wait("the restored workspace", |phone| phone.chat_shown().as_ref() == Some(&receiver));
}
