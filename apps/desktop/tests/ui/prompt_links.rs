#![cfg(test)]

use gpui_kit::{AppContext as _, ClipboardItem, SharedString, TestAppContext};
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::link::Link;
use protocol::model::{DraftToKeep, Title, WorkspaceStatus};
use test_hub::Turn;

use crate::queue::{at_work, id, open_edit, queued};
use crate::support::{Ui, one_chat, open_on_the_chat, sidebar_row};

#[gpui_kit::test]
fn a_workspace_copied_from_the_sidebar_can_be_pasted_edited_sent_and_opened(cx: &mut TestAppContext) {
    let (hub, start) = one_chat(Turn::Idle, vec![]);
    let asked = hub.asked();
    let project = hub.project("timetables");
    let workspace = hub.workspace(&project, "tracks");
    let other = hub.chat(&workspace, Turn::Idle, vec![]);
    let link = Link::Workspace(workspace.clone()).to_string();
    let mut ui = open_on_the_chat(cx, &hub, &start);
    ui.input("Check ");
    ui.right_click(sidebar_row(&workspace));
    ui.click_menu_item("Copy link");
    assert_eq!(ui.active_chat(), start);
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()), Some(link.clone()));

    ui.press("secondary-v");
    assert_eq!(ui.composer_text(), format!("Check {link}"));
    ui.press("backspace");
    assert_eq!(ui.composer_text(), "Check ");
    ui.press("secondary-z");
    ui.input(" for tests.");
    let sent = format!("Check {link} for tests.");
    assert_eq!(ui.composer_text(), sent);
    ui.press("enter");
    ui.wait("the full address in the prompt", |_| asked.submitted().is_some_and(|prompt| prompt.text == sent));
    let chip = SharedString::from(format!("chip/{link}/6"));
    ui.wait("the workspace chip in the sent prompt", |ui| ui.has(chip.clone()));
    ui.click(chip);
    ui.wait("the other workspace's chat", |ui| ui.transcript().is_some() && ui.active_chat() == other);
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn a_typed_link_stays_editable_until_the_word_ends(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let pane = ui.pane().unwrap();
    ui.input("Check roundhouse://workspace/");
    ui.input("w");
    assert!(ui.cx.read_entity(&pane, |p, cx| p.composer().read(cx).tokens().is_empty()));
    ui.press("backspace");
    assert_eq!(ui.composer_text(), "Check roundhouse://workspace/");
    for c in hub.workspaces()[0].id.as_str().chars() {
        ui.input(&c.to_string());
    }
    ui.input(" ");
    assert_eq!(ui.cx.read_entity(&pane, |p, cx| p.composer().read(cx).tokens().len()), 1);
    ui.press("backspace");
    ui.press("backspace");
    assert_eq!(ui.composer_text(), "Check ");
}

#[gpui_kit::test]
fn a_pasted_project_chat_and_proposal_use_the_same_links_in_the_draft_and_sent_prompt(cx: &mut TestAppContext) {
    use spec_screens::proposal_chats as proposals;

    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let project = hub.project("yards");
    let workspace = hub.workspace(&project, "tracks");
    let other = hub.chat(&workspace, Turn::Idle, proposals::events());
    hub.set_title(&other, Title::tidied("Late arrivals"));
    let mut proposal = proposals::proposal(&hub.chat_row(&other), vec![proposals::first(None)]);
    proposal.current.proposed.title = "Choose the timetable".into();
    hub.add_proposal(&proposal);
    let links = [Link::Project(project), Link::Chat(other), Link::Proposal(proposal.id.clone())];
    let text = format!("See {}, {}, and {}", links[0], links[1], links[2]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("toggle-sidebar");
    ui.paste_text(&text);
    let pane = ui.pane().unwrap();
    assert_eq!(ui.cx.read_entity(&pane, |p, cx| p.composer().read(cx).tokens().len()), 3);
    ui.wait("the three titles, including the proposal from another workspace", |ui| {
        let shown = ui.texts_shown();
        shown.contains("yards") && shown.contains("Late arrivals") && shown.contains("Choose the timetable")
    });
    assert_eq!(ui.composer_text(), text);
    ui.press("backspace");
    ui.wait("the deleted proposal to stop being followed", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_none()
    });
    ui.press("secondary-z");
    ui.wait("the proposal to be followed again after undo", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_some()
    });
    assert_eq!(ui.composer_text(), text);
    ui.press("enter");
    for link in links {
        let at = text.find(&link.to_string()).unwrap();
        let chip = SharedString::from(format!("chip/{link}/{at}"));
        ui.wait("the same link in the sent prompt", |ui| ui.has(chip.clone()));
    }
}

#[gpui_kit::test]
fn copying_a_sentence_with_two_chips_returns_both_addresses_and_keeps_the_punctuation(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let link = Link::Workspace(hub.workspaces()[0].id.clone());
    let sentence = format!("See ({link}), then {link}.");
    ui.paste_text(&sentence);
    ui.press("backspace");
    assert_eq!(ui.composer_text(), sentence.trim_end_matches('.'));
    ui.press("backspace");
    assert_eq!(ui.composer_text(), format!("See ({link}), then "));
    ui.press("secondary-z");
    ui.input(".");
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()), Some(sentence));
}

#[gpui_kit::test]
fn a_restored_draft_shows_the_current_workspace_title_and_keeps_a_missing_address(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let workspace = hub.workspace(&hub.projects()[0].id, "tracks");
    hub.update_workspace(&workspace, |w| {
        w.title = Title::tidied("Check the timetable");
        w.status = WorkspaceStatus::Archived;
    });
    let link = Link::Workspace(workspace.clone()).to_string();
    let text = format!("See {link} and roundhouse://workspace/missing");
    let elsewhere = hub.connect("elsewhere").unwrap();
    test_hub::save_composer(&elsewhere, &chat, DraftToKeep::new(&text));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("both chips in the draft", |ui| {
        let shown = ui.texts_shown();
        shown.contains("Check the timetable") && shown.contains("Workspace not found")
    });
    hub.update_workspace(&workspace, |w| w.title = Title::tidied("Compare schedules"));
    ui.wait("the new title on the chip", |ui| ui.texts_shown().contains("Compare schedules"));
    assert_eq!(ui.composer_text(), text);
    ui.press("backspace");
    assert_eq!(ui.composer_text(), format!("See {link} and "));
}

#[gpui_kit::test]
fn the_first_prompt_keeps_the_address_through_paste_restore_and_creation(cx: &mut TestAppContext) {
    use protocol::model::NewWorkspaceDraftToKeep;

    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let asked = hub.asked();
    let link = Link::Workspace(hub.workspaces()[0].id.clone()).to_string();
    let elsewhere = hub.connect("elsewhere").unwrap();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let text = format!("Check {link}");
    elsewhere
        .new_workspace_draft_keep(&NewWorkspaceDraftToKeep { text: text.clone(), ..NewWorkspaceDraftToKeep::default() })
        .unwrap();
    ui.open_new_workspace();
    ui.wait("the draft from the other window", |ui| ui.dialog_text() == text);
    ui.press("backspace");
    assert_eq!(ui.dialog_text(), "Check ");
    ui.paste_text(&link);
    ui.press("backspace");
    assert_eq!(ui.dialog_text(), "Check ");
    ui.press("secondary-z");
    assert_eq!(ui.dialog_text(), text);
    ui.create_workspace();
    assert_eq!(asked.last_input::<(NewWorkspaceCreate,)>("Workspaces.create").unwrap().0.made_of.text, text);
}

#[gpui_kit::test]
fn a_proposal_in_the_first_prompt_is_followed_only_while_visible(cx: &mut TestAppContext) {
    use spec_screens::proposal_chats as proposals;

    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let workspace = hub.workspace(&hub.projects()[0].id, "tracks");
    let other = hub.chat(&workspace, Turn::Idle, proposals::events());
    let mut proposal = proposals::proposal(&hub.chat_row(&other), vec![proposals::first(None)]);
    proposal.current.proposed.title = "Choose the timetable".into();
    hub.add_proposal(&proposal);
    ui.open_new_workspace();
    ui.paste_text(&Link::Proposal(proposal.id.clone()).to_string());
    ui.wait("the proposal's title", |ui| ui.texts_shown().contains("Choose the timetable"));
    ui.press("escape");
    ui.wait("the hidden draft to let go of its proposal", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_none()
    });
    ui.open_new_workspace();
    ui.wait("the proposal to return", |ui| ui.view().records().proposal_listing(&proposal.id).is_some());
    ui.press("backspace");
    assert_eq!(ui.dialog_text(), "");
    ui.wait("the removed chip to stop following the proposal", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_none()
    });
}

#[gpui_kit::test]
fn a_proposal_in_a_chats_draft_is_followed_only_while_its_chat_is_in_front(cx: &mut TestAppContext) {
    use spec_screens::proposal_chats as proposals;

    let (hub, chat) = one_chat(Turn::Idle, vec![]);
    let other = hub.chat(&hub.workspaces()[0].id, Turn::Idle, vec![]);
    let elsewhere = hub.chat(&hub.workspace(&hub.projects()[0].id, "tracks"), Turn::Idle, proposals::events());
    let proposal = proposals::proposal(&hub.chat_row(&elsewhere), vec![proposals::first(None)]);
    hub.add_proposal(&proposal);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let followed = |ui: &mut Ui<'_>| ui.view().records().proposal_listing(&proposal.id).is_some();
    ui.paste_text(&Link::Proposal(proposal.id.clone()).to_string());
    ui.wait("the draft's proposal to be followed", followed);

    ui.activate_chat(&other);
    ui.wait("the draft behind another chat to let go of it", |ui| !followed(ui));
    ui.activate_chat(&chat);
    ui.wait("the proposal to be followed again", followed);
    ui.click("home");
    ui.wait("the draft behind Home to let go of it", |ui| !followed(ui));
}

#[gpui_kit::test]
fn editing_a_queued_prompt_keeps_links_whole_and_saves_their_addresses(cx: &mut TestAppContext) {
    let (_hub, mut ui, done) = at_work(cx);
    let link = Link::Workspace(ui.view().selected().unwrap().clone()).to_string();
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
