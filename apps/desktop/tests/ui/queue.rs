//! The queue's rules are the hub's, tested in `crates/hub/src/hub/queues/tests/`, so each here is an example.

#![cfg(test)]

use gpui_kit::{
    AppContext as _, ClipboardItem, ElementId, Image, ImageFormat, ScrollDelta, SharedString, TestAppContext, point, px,
};
use protocol::capability::settings::Effort;
use protocol::client::chat_controls::ChatStatus;
use protocol::client::queue::{Queue, QueueRow};
use protocol::event::EventBody;
use protocol::prompt::Prompt;
use test_hub::events::{first_turn, user_prompt};
use test_hub::{AgentGate, TestHub, Turn};

use crate::steering::{start_working, working};
use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

/// As the rows are drawn from it, so a prompt found in it can be pointed at.
pub(crate) fn queued(ui: &Ui) -> Vec<QueueRow> {
    ui.pane().map_or_default(|pane| ui.cx.read_entity(&pane, |p, _| p.queued().to_vec()))
}

/// Until someone sends a prompt.
pub(crate) fn held(ui: &Ui) -> bool {
    ui.chat_controls()
        .is_some_and(|view| view.activity.status == ChatStatus::Stopped || view.delivery.suspended.is_some())
}

pub(crate) fn id(name: &str, prompt: &QueueRow) -> ElementId {
    ElementId::Name(SharedString::from(format!("{name}-{}", prompt.client_msg_id)))
}

pub(crate) fn open_edit(ui: &mut Ui, row: &QueueRow) {
    ui.click(id("edit-queued", row));
    ui.wait("the full prompt to edit", |ui| ui.visible(id("queued-editing", row)));
}

/// Points until the button shows, since what the hub says meanwhile can move the row out from under the pointer.
fn send_now(ui: &mut Ui, prompt: &QueueRow) {
    ui.wait("the button that sends it", |ui| {
        ui.hover(id("queued", prompt));
        ui.visible(id("send-queued", prompt))
    });
    ui.click(id("send-queued", prompt));
}

pub(crate) fn at_work(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, AgentGate) {
    let (hub, mut ui) = scripted_workspace(cx);
    let done = working(&hub, &mut ui);
    (hub, ui, done)
}

#[gpui_kit::test]
fn a_prompt_with_another_model_waits_for_the_turn_and_a_queued_one_keeps_its_choice(cx: &mut TestAppContext) {
    let (hub, mut ui, done) = at_work(cx);
    let chat = ui.active_chat();
    let model = || hub.controls(&chat).agent.selection.model;
    let original = model();
    ui.choose_model("model-picker", "Sonnet");
    ui.wait("Sonnet in the picker and the hub", |ui| {
        ui.label("model-picker").as_deref() == Some("Sonnet Extra high")
            && hub.controls(&chat).composer_selection().model.as_str() == "sonnet"
    });
    ui.wait_for_commands();
    let hint = ui.label("composer-warning").unwrap();
    assert!(hint.starts_with("This turn is using Opus"), "{hint}");
    assert!(hint.contains("Your prompt waits for it to end, then uses Sonnet"), "{hint}");
    ui.paste_text("say:checked");
    ui.press("enter");
    ui.wait("the prompt to say what it waits for", |ui| !ui.shown("prompt-note/").is_empty());
    assert_eq!((ui.composer_text(), ui.view().latest_error()), (String::new(), None));
    assert_eq!(model(), original);
    ui.paste_text("say:reviewed");
    ui.press("secondary-enter");
    ui.wait("the queued review", |ui| queued(ui).len() == 1);
    assert_eq!(queued(&ui)[0].selection.as_ref().unwrap().model.as_str(), "sonnet");
    let queued_review = queued(&ui).remove(0);
    assert!(
        !ui.has(id("queued-model", &queued_review)),
        "the queue matches the composer, even during another model's turn"
    );
    ui.input("still writing");
    ui.press(if cfg!(target_os = "macos") { "secondary-escape" } else { "secondary-0" });
    ui.wait("back to the running model", |ui| {
        let chat = hub.controls(&chat);
        ui.label("model-picker").as_deref() == Some("Opus Extra high")
            && chat.composer_selection() == chat.agent.selection
    });
    assert!(!ui.has("composer-warning"));
    assert_eq!(ui.composer_text(), "still writing");
    assert_eq!(model(), original);
    assert!(ui.label(id("queued-model", &queued_review)).unwrap().contains("Sonnet"));
    done.open();
    ui.wait_idle_with("both on Sonnet, in order", |text| {
        text.find("checked").zip(text.find("reviewed")).is_some_and(|(sent, queued)| sent < queued)
    });
    assert!(model().as_str() == "sonnet" && queued(&ui).is_empty());
    assert_eq!(hub.controls(&chat).composer_selection().model, original);
}

#[gpui_kit::test]
fn enter_and_send_now_can_each_change_effort_once_the_agent_has_read_the_prompt_before(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let take = hub.gate();
    let gate = take.clone();
    hub.queue_turn(move |mut turn| {
        let gate = gate.clone();
        async move {
            assert!(turn.wait(&gate).await);
            let (_, first) = turn.next_steer().await.unwrap();
            assert_eq!(first.text, "check");
            assert_eq!(turn.settings().effort, Some(Effort::Medium));
            let (_, second) = turn.next_steer().await.unwrap();
            assert_eq!(second.text, "review");
            assert_eq!(turn.settings().effort, Some(Effort::Xhigh));
            turn.say("both received");
        }
    });
    start_working(&mut ui);
    let chat = ui.active_chat();
    let effort = || hub.controls(&chat).agent.selection.effort;
    ui.paste_text("review");
    ui.press("secondary-enter");
    ui.wait("the queued review", |ui| queued(ui).len() == 1);
    let review = queued(&ui).remove(0);
    ui.choose_model("model-picker", "Opus medium");
    ui.wait("the effort ready to steer", |ui| {
        ui.label("model-picker").as_deref() == Some("Opus Medium") && !ui.has("composer-warning")
    });
    assert!(
        ui.label(id("queued-model", &review)).unwrap().contains("Extra high"),
        "an effort change alone distinguishes the prompt"
    );
    ui.paste_text("check");
    ui.press("enter");
    // Sending the queued one takes no place in the line the chat's prompts are saved in.
    ui.wait("the check to be saved", |ui| {
        ui.events()
            .iter()
            .any(|e| matches!(&e.body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text == "check"))
    });
    send_now(&mut ui, &review);
    ui.wait("it to leave the queue, behind the prompt before it", |ui| queued(ui).is_empty());
    take.open();
    ui.wait_idle_with("both steers in one turn", |text| text.contains("both received"));
    assert_eq!(effort(), Effort::Xhigh);
    assert!(queued(&ui).is_empty());
}

#[gpui_kit::test]
fn cmd_enter_queues_what_can_be_changed_or_taken_out_until_the_hub_sends_it_once_the_turn_ends(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, done) = at_work(cx);

    ui.paste_text("say:kept");
    ui.press("secondary-enter");

    assert_eq!(ui.composer_text(), "");
    ui.wait("the queue to show it", |ui| queued(ui).len() == 1 && ui.visible("queue"));
    ui.paste_text("say:taken out");
    ui.press("secondary-enter");
    ui.wait("both in the queue", |ui| queued(ui).len() == 2);
    let (first, second) = (queued(&ui)[0].clone(), queued(&ui)[1].clone());

    ui.hover(id("queued", &first));
    open_edit(&mut ui, &first);
    ui.press("secondary-a");
    ui.paste_text("say:changed");
    ui.press("enter");
    ui.hover(id("queued", &second));
    ui.click(id("remove-queued", &second));

    ui.wait("the change and the removal", |ui| {
        let queue = queued(ui);
        queue.len() == 1 && queue[0].client_msg_id == first.client_msg_id && queue[0].preview == "say:changed"
    });
    ui.hover(id("queued", &first));
    open_edit(&mut ui, &first);
    ui.input(" and then some");
    ui.press("escape");
    assert!(ui.has(id("queued", &first)), "after Escape, the text shows again, not the editor");
    ui.input("typed after");
    assert_eq!(ui.composer_text(), "typed after", "back in the composer");
    assert_eq!(queued(&ui)[0].preview, "say:changed", "and the queued prompt is as it was");

    done.open();
    ui.wait_idle_with("the changed prompt's answer", |text| text.contains("changed"));
    assert!(!ui.assistant_text().contains("kept") && !ui.assistant_text().contains("taken out"));
    let ends = ui.events().iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
    assert_eq!(ends, 2, "the changed prompt starts a new turn");
    ui.wait("the queue to go", |ui| queued(ui).is_empty() && !ui.has("queue"));
}

#[gpui_kit::test]
fn the_edit_stays_open_when_writing_in_chat_and_only_changes_its_row(cx: &mut TestAppContext) {
    let (_hub, mut ui, done) = at_work(cx);
    ui.input("First");
    ui.press("secondary-enter");
    ui.wait("the queued prompt", |ui| queued(ui).len() == 1);
    let first = queued(&ui).remove(0);
    ui.input("Draft");
    ui.hover(id("queued", &first));
    open_edit(&mut ui, &first);
    ui.press("secondary-a");
    ui.input("Edited");
    ui.click("composer");
    ui.input(" in chat");
    assert_eq!(ui.composer_text(), "Draft in chat");
    assert!(ui.visible("save-queued-edit"));
    ui.click("cancel-queued-edit");
    assert_eq!(queued(&ui)[0].preview, "First");
    ui.hover(id("queued", &first));
    open_edit(&mut ui, &first);
    ui.press("secondary-a");
    ui.input("Second");
    ui.click("save-queued-edit");
    ui.wait("only the new text in the row", |ui| queued(ui)[0].preview == "Second");
    assert_eq!(ui.composer_text(), "Draft in chat");
    done.open();
    ui.wait_idle_with("the edited prompt's reply", |text| text.contains("Second"));
}

#[gpui_kit::test]
fn the_arrow_on_a_queued_prompt_steers_the_agent_with_it_or_sends_it_once_a_stop_has_held_the_queue(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui) = scripted_workspace(cx);
    let done = hub.gate();
    let turn_done = done.clone();
    hub.queue_turn(move |mut turn| {
        let done = turn_done.clone();
        async move {
            assert!(turn.wait(&done).await);
            let (_, steered) = turn.next_steer().await.expect("steered prompt");
            turn.say(steered.text);
        }
    });
    start_working(&mut ui);
    ui.paste_text("say:steered from the queue");
    ui.press("secondary-enter");
    ui.wait("it to be queued", |ui| queued(ui).len() == 1);
    let prompt = queued(&ui)[0].clone();
    assert!(!ui.visible(id("send-queued", &prompt)), "only with the pointer over it");

    send_now(&mut ui, &prompt);

    ui.wait("it to leave the queue", |ui| queued(ui).is_empty());
    done.open();
    ui.wait_idle_with("the steered answer", |text| text.contains("steered from the queue"));
    // The record can say the agent is idle before the chat has the event that ended its turn, since the two come by
    // different subscriptions.
    ui.wait("the turn to end", |ui| ui.events().iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. })));
    let events = ui.events();
    let at = |found: fn(&EventBody) -> bool| events.iter().position(|e| found(&e.body)).unwrap();
    let sent = at(
        |body| matches!(body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text.contains("steered")),
    );
    let ended = at(|body| matches!(body, EventBody::TurnEnded { .. }));
    assert!(sent < ended, "into the running turn, not one after it");

    let _stopped = working(&hub, &mut ui);
    ui.paste_text("say:after the stop");
    ui.press("secondary-enter");
    ui.wait("the prompt after the stop to be queued", |ui| queued(ui).len() == 1);
    ui.press("secondary-.");
    let prompt = queued(&ui)[0].clone();
    ui.wait("the queue to wait", |ui| held(ui));
    assert!(!ui.visible(id("send-queued", &prompt)), "only with the pointer over it, even held");
    send_now(&mut ui, &prompt);
    ui.wait_idle_with("the held prompt's answer", |text| text.contains("after the stop"));
    ui.wait("the queue to go", |ui| queued(ui).is_empty() && !ui.has(id("send-queued", &prompt)));
}

#[gpui_kit::test]
fn cmd_enter_queues_a_prompt_with_its_files_which_shows_while_they_re_added_and_the_agent_gets_them(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui, done) = at_work(cx);
    let png = crate::attachments::png();
    let len = png.len();
    hub.queue_turn(|mut turn| async move {
        let [file] = turn.prompt.files.as_slice() else { panic!("one queued screenshot") };
        let bytes = turn.attachment_bytes(&file.path).expect("written to worker");
        assert_eq!(bytes, crate::attachments::png());
        let image = &file.attachment;
        turn.say(format!(
            "attached: {} {} bytes | {}: on disk, {} bytes",
            image.media_type.mime(),
            image.size_bytes,
            image.name,
            bytes.len(),
        ));
    });
    // Hold the upload until the pending row is checked, independently of file size or machine load.
    ui.wait_for_the_sidebar_of_changes();
    hub.wire().held_replies.hold();
    ui.paste(ClipboardItem::from(Image::from_bytes(ImageFormat::Png, png)));
    ui.wait("the image to be attached", |ui| ui.attached() == ["Pasted image.png"]);
    let review = "Review the attached image. ".repeat(12);
    ui.paste_text(&review);

    ui.press("secondary-enter");

    assert_eq!(ui.composer_text(), "");
    assert!(ui.attached().is_empty(), "queueing takes what was attached");
    assert!(ui.visible("queue") && queued(&ui).is_empty(), "it shows before the hub has it");
    hub.wire().held_replies.let_go();
    ui.wait("the queue to show it with its file, from the hub", |ui| {
        let queue = queued(ui);
        queue.first().is_some_and(|prompt| prompt.file_count == 1 && ui.visible(id("queued-files", prompt)))
    });
    assert_eq!(ui.shown("queued-files-").len(), 1, "it shows once, not again as pending");
    let first = queued(&ui).remove(0);
    let clip = id("queued-files", &first);
    let right = ui.bounds(clip.clone()).right();
    ui.hover(id("queued", &first));
    let edit = ui.bounds(id("edit-queued", &first));
    let after = ui.bounds(clip).right();
    assert!(after <= edit.left(), "hover moved the clip from {right:?} to {after:?} under {edit:?}");
    assert!(edit.left() < right, "the prompt uses the full row until hover");

    assert_eq!(hub.asked().count("attachment_read"), 0);
    hub.wire().held_replies.hold();
    open_edit(&mut ui, &first);
    let files = ui.wait_for_queued_text(&review).prompt.files;
    let file = &files[0].id;
    assert!(ui.has(SharedString::from(format!("queued-file-{file}"))));
    ui.press("secondary-a");
    ui.input("Check the screenshot.");
    hub.wire().held_replies.let_go();
    let image = SharedString::from(format!("queued-image-{file}"));
    ui.wait("the preview to replace the filename", |ui| ui.visible(image.clone()));
    ui.click("save-queued-edit");
    assert_eq!(ui.wait_for_queued_text("Check the screenshot.").prompt.files, files);

    done.open();
    let said = format!("attached: image/png {len} bytes | Pasted image.png: on disk, {len} bytes");
    ui.wait_idle_with("the agent to get the image", |text| text.ends_with(&said));
    ui.wait("the queue to go", |ui| queued(ui).is_empty() && !ui.has("queue"));
    assert_eq!(hub.asked().count("attachment_read"), 1, "the sent prompt reuses the preview");
}

#[gpui_kit::test]
fn a_long_queue_scrolls_rather_than_pushing_the_composer_out_of_the_window(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Working, first_turn(user_prompt("Work on it."), []));
    let count = Queue::PAGE_SIZE + 2;
    let prompts = Vec::from_fn(count, |i| crate::support::queued_prompt(format!("q{i}"), format!("say:queued {i}")));
    hub.set_queue(&chat, prompts, false);
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the whole queue", |ui| queued(ui).len() == count && ui.visible("queue"));

    assert!(ui.visible("stop"), "the composer's controls stay in the window");
    let last = queued(&ui)[count - 1].clone();
    assert!(!ui.visible(id("queued", &last)), "the queue keeps to its height");
    ui.scroll(id("queued", &queued(&ui)[0]), ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(ui.visible(id("queued", &last)), "and scrolls to the rest");
    assert!(ui.visible("stop"));
    ui.hover(id("queued", &last));
    open_edit(&mut ui, &last);
    ui.input(" and more");
    let first = queued(&ui)[0].client_msg_id.clone();
    let other = hub.connect("other").unwrap();
    other.send(|api: protocol::client::prompts::PromptsClient| api.withdraw(chat, first)).wait().unwrap().unwrap();
    ui.wait("the later page to shift", |ui| queued(ui).len() == count - 1);
    assert!(ui.visible(id("queued-editing", &last)), "editing keeps the last row in view");
    ui.press("escape");
    assert!(ui.visible(id("queued", &last)));
}

#[gpui_kit::test]
fn editing_a_queued_prompt_keeps_links_whole_and_saves_their_addresses(cx: &mut TestAppContext) {
    let (_hub, mut ui, done) = at_work(cx);
    let link = protocol::link::Link::Workspace(ui.view().selected().unwrap().clone()).to_string();
    ui.paste_text(&format!("Check {link}"));
    ui.press("secondary-enter");
    ui.wait("the prompt to edit", |ui| queued(ui).len() == 1);
    let prompt = &queued(&ui)[0];
    ui.hover(id("queued", prompt));
    open_edit(&mut ui, prompt);
    assert!(ui.has(("prompt-link", "Check ".len())), "the restored link is a chip");
    ui.press("end");
    ui.press("backspace");
    ui.input("this ");
    ui.paste_text(&link);
    ui.press("backspace");
    ui.input("workspace ");
    ui.paste_text(&link);
    assert!(ui.has(("prompt-link", "Check this workspace ".len())), "the pasted link is a chip");
    ui.press("enter");
    let edited = format!("Check this workspace {link}");
    ui.wait_for_queued_text(&edited);
    done.open();
    ui.wait_idle_with("the agent to echo the edited link", |text| text.contains(&edited));
}
