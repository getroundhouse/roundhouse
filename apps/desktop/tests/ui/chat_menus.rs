#![cfg(test)]

use desktop_scenes::support::MENU;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext, point, px};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Fetch, WebSearch};
use protocol::capability::calls::output::{CallOutput, WebResult};
use protocol::event::{ContentBlock, EventBody};
use protocol::link::Link;
use protocol::model::{Title, WorkspaceStatus};
use test_hub::Turn;
use test_hub::events::{read, text, typed_call, typed_result, user_prompt};

use crate::support::{Ui, home_row, one_chat, open_on_the_chat, project_row, scripted_workspace, sidebar_row};

fn copied(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_from_clipboard().and_then(|item| item.text())
}

fn named(id: String) -> ElementId {
    ElementId::Name(SharedString::from(id))
}

/// Near the start of the `n`th paragraph down the chat.
fn right_click_paragraph(ui: &mut Ui<'_>, n: usize) {
    let paragraph = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.drawn_leaf_bounds())[n];
    ui.right_click_at(point(paragraph.left() + px(3.0), paragraph.center().y));
}

#[gpui_kit::test]
fn a_replys_text_is_copied_whole_or_as_far_as_its_selected_and_a_link_in_it_by_its_address(cx: &mut TestAppContext) {
    let reply = "The **signal** is clear.\n\n[Timetable](https://example.org/timetable) says so.\n\n[Notes][1]\n\n[1]: https://example.org/notes";
    let (hub, chat) = one_chat(Turn::Idle, vec![user_prompt("Is it clear?"), text("msg-1", reply)]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    // The agent hasn't read the prompt as far as this chat says, so it's last.
    let (signal, timetable, notes, prompt) = (0, 1, 2, 3);
    ui.wait("the reply", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.drawn_leaf_bounds().len()) == prompt + 1
    });

    right_click_paragraph(&mut ui, signal);
    assert_eq!(ui.labels_in(MENU), ["Copy reply"]);
    ui.click_menu_item("Copy reply");
    assert_eq!(copied(&ui).as_deref(), Some(reply), "as the agent wrote it");

    for (linked, address) in [(timetable, "https://example.org/timetable"), (notes, "https://example.org/notes")] {
        right_click_paragraph(&mut ui, linked);
        assert_eq!(ui.labels_in(MENU), ["Open link", "Copy link"]);
        ui.click_menu_item("Copy link");
        assert_eq!(copied(&ui).as_deref(), Some(address));
        assert_eq!(ui.cx.opened_url(), None, "the right-click doesn't open it");
    }

    right_click_paragraph(&mut ui, prompt);
    assert!(!ui.has(MENU), "a prompt with nothing selected has nothing to offer");
    ui.press("secondary-a");
    right_click_paragraph(&mut ui, prompt);
    assert_eq!(ui.labels_in(MENU), ["Copy"]);
    ui.click_menu_item("Copy");
    let said = copied(&ui).unwrap();
    assert!(said.contains("Is it clear?") && said.contains("The signal is clear."), "{said:?}");
    right_click_paragraph(&mut ui, timetable);
    assert_eq!(ui.labels_in(MENU), ["Open link", "Copy link", "Copy"], "and it's still selected");
    ui.click_menu_item("Open link");
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://example.org/timetable"));
}

#[gpui_kit::test]
fn a_link_in_a_prompt_or_a_thought_is_copied_by_its_address(cx: &mut TestAppContext) {
    let (asked, thought) = ("https://example.org/asked", "https://example.org/thought");
    let thinking = format!("Who knows?\n\n[The timetable]({thought}) may say.");
    let thinking = EventBody::Assistant {
        message_id: Some("msg-1".into()),
        subagent: None,
        model: None,
        blocks: vec![ContentBlock::Thinking { form: None, text: thinking }],
        first_index: None,
    };
    let (hub, chat) = one_chat(Turn::Idle, vec![user_prompt(asked), thinking]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click_labelled("Thinking", 0);
    let paragraphs = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.drawn_leaf_bounds().len());

    let mut found = Vec::new();
    for paragraph in 0..paragraphs {
        right_click_paragraph(&mut ui, paragraph);
        if ui.shows_label(MENU, "Copy link") {
            ui.click_menu_item("Copy link");
            found.extend(copied(&ui));
        }
    }
    found.sort();
    assert_eq!(found, [asked, thought]);
}

#[gpui_kit::test]
fn a_chats_chip_and_its_tab_give_its_link_and_the_tab_closes_it(cx: &mut TestAppContext) {
    let (hub, target) = one_chat(Turn::Idle, vec![user_prompt("Check the signals.")]);
    hub.set_title(&target, Title::tidied("Signals"));
    let link = Link::Chat(target.clone()).to_string();
    let workspace = hub.workspaces()[0].id.clone();
    let start = hub.chat(&workspace, Turn::Idle, vec![user_prompt("Where?"), text("m", &format!("[it]({link})"))]);
    let mut ui = open_on_the_chat(cx, &hub, &start);
    ui.wait("the chip", |ui| !ui.shown("chip/").is_empty());
    let chip = ui.shown("chip/").remove(0);

    ui.right_click(chip.clone());
    assert_eq!(ui.labels_in(MENU), ["Open", "Copy link"]);
    ui.click_menu_item("Copy link");
    assert_eq!(copied(&ui).as_deref(), Some(link.as_str()));
    ui.right_click(chip);
    ui.click_menu_item("Open");
    ui.wait("the chat", |ui| ui.transcript().is_some() && ui.active_chat() == target);

    ui.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
    ui.right_click(named(format!("chat-{target}")));
    assert_eq!(ui.labels_in(MENU), ["Rename…", "Copy link", "Close tab"]);
    ui.click_menu_item("Copy link");
    assert_eq!(copied(&ui), Some(link));
    ui.right_click(named(format!("chat-{target}")));
    ui.click_menu_item("Close tab");
    ui.wait("the chat closed", |ui| ui.open_chats() == [start.clone()]);
}

#[gpui_kit::test]
fn a_projects_heading_gives_its_link_a_new_workspace_and_its_settings(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let project = hub.projects()[0].id.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.right_click(project_row(&project));
    assert_eq!(ui.labels_in(MENU), ["New workspace", "Copy link", "Project settings"]);
    ui.click_menu_item("Copy link");
    assert_eq!(copied(&ui), Some(Link::Project(project.clone()).to_string()));
    ui.right_click(project_row(&project));
    ui.click_menu_item("New workspace");
    ui.wait("the dialog, for this project", |ui| {
        ui.has("new-workspace-writing") && ui.cx.read_entity(&ui.dialog(), |dialog, _| dialog.project() == &project)
    });
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    ui.right_click(project_row(&project));
    ui.click_menu_item("Project settings");
    ui.wait("the project's settings", |ui| !ui.labelled("Archive project").is_empty());
}

#[gpui_kit::test]
fn a_workspace_on_home_has_its_sidebar_rows_menu_and_an_archived_one_is_restored_from_it(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let project = hub.projects()[0].id.clone();
    let shown = hub.workspaces()[0].id.clone();
    let archived = hub.workspace(&project, "done");
    hub.update_workspace(&archived, |w| w.status = WorkspaceStatus::Archived);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.right_click(sidebar_row(&shown));
    ui.wait("the menu's chats", |ui| ui.shows_label(MENU, "Archive"));
    let in_the_sidebar = ui.labels_in(MENU);
    ui.press("escape");
    ui.click("home");
    ui.wait("Home", |ui| ui.has(home_row(&shown)) && ui.has(home_row(&archived)));

    ui.right_click(home_row(&shown));
    ui.wait("its chats", |ui| ui.shows_label(MENU, "Archive"));
    assert_eq!(ui.labels_in(MENU), in_the_sidebar);
    ui.press("escape");

    ui.right_click(home_row(&archived));
    assert_eq!(ui.labels_in(MENU), ["Restore", "Copy link"]);
    ui.click_menu_item("Restore");
    ui.wait("it back", |ui| {
        ui.view().records().workspace(&archived).is_some_and(|w| w.status == WorkspaceStatus::Ready)
    });
}

#[gpui_kit::test]
fn a_site_and_a_file_a_call_names_have_the_menus_they_have_in_a_reply(cx: &mut TestAppContext) {
    let url = "https://example.org/guide";
    let fetch = Call::Fetch(Fetch { url: url.into(), asking: None });
    let search = WebSearch { query: "the guide".into(), only_domains: Vec::new(), not_domains: Vec::new() };
    let page = WebResult { title: "The guide".into(), url: "https://example.org/found".into(), snippet: None };
    let events = vec![
        user_prompt("Read the guide."),
        typed_call("fetch", "tool-1", fetch),
        read("read", "tool-2", "/workspaces/ledger/src/lib.rs"),
        typed_call("search", "tool-3", Call::WebSearch(search)),
        typed_result("tool-3", CallOutput::WebResults { results: vec![page], summary: None }, false),
    ];
    let (hub, chat) = one_chat(Turn::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the chips", |ui| !ui.shown("call-site/").is_empty() && !ui.shown("call-file/").is_empty());

    let site = ui.shown("call-site/").remove(0);
    ui.right_click(site);
    assert_eq!(ui.labels_in(MENU), ["Open link", "Copy link"]);
    ui.click_menu_item("Copy link");
    assert_eq!(copied(&ui).as_deref(), Some(url));

    let file = ui.shown("call-file/").remove(0);
    ui.right_click(file);
    assert_eq!(ui.labels_in(MENU)[..3], ["Open file", "Show in All files", "Add to prompt"]);
    ui.click_menu_item("Copy path");
    assert_eq!(copied(&ui).as_deref(), Some("src/lib.rs"), "from the top of the worktree");

    ui.click_labelled("Search the web", 0);
    let found = ui.shown("link").remove(0);
    ui.right_click(found);
    assert_eq!(ui.labels_in(MENU), ["Open link", "Copy link"]);
    ui.click_menu_item("Copy link");
    assert_eq!(copied(&ui).as_deref(), Some("https://example.org/found"));
}

#[gpui_kit::test]
fn a_long_reply_isnt_offered_whole_while_only_its_start_is_here(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        turn.say("The sidebar keeps its width.\n\n".repeat(700));
    });
    hub.wire().hold_seven("Transcripts.read_part");
    ui.paste_text("What changed?");
    ui.press("enter");
    ui.wait("its start", |ui| {
        ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| {
            (0..t.log().row_count())
                .filter_map(|ix| t.log().row(ix))
                .any(|row| row.items().iter().any(|item| !item.partials.is_empty()))
                && t.drawn_leaf_bounds().len() > 1
        })
    });

    // The chat follows its end, so the start of what's here is out of sight.
    let last = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.drawn_leaf_bounds().len()) - 1;
    right_click_paragraph(&mut ui, last);
    assert!(ui.labels_in(MENU).is_empty());
}
