#![cfg(test)]

use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::capability::settings::Effort;
use protocol::client::chat_controls::ChatStatus;
use protocol::client::chats::{ChatCreate, ChatRefusal, ChatsClient};
use protocol::event::{EventBody, TaskKind};
use protocol::fixtures::pull_request_wait;
use protocol::model::{ChatId, Follow, ModelName, Title, ToldBy};
use test_hub::events::{
    finished_turn, first_turn, in_background, monitor, printed, replied, said, task, text, user_prompt,
};
use test_hub::{TestHub, Turn};

use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

/// The keyboard opens a chat for every press, even one pressed before the hub has answered for the one before it.
#[gpui_kit::test]
fn a_new_workspace_starts_with_one_chat_and_the_keyboard_opens_moves_between_and_closes_chats(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    hub.project("signals");
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    ui.click("new-workspace-empty");
    let workspace = ui.wait_for_a_new_workspace(before);
    // Wait until any initial chat creation and pending hub commands have settled.
    ui.wait("the workspace's initial chat to settle", |ui| {
        ui.pane().is_some_and(|pane| !ui.cx.read_entity(&pane, |p, _| p.creating_chat()))
    });
    ui.wait_for_commands();
    assert_eq!(ui.open_chats().len(), 1, "a new workspace has one chat open");
    assert_eq!(test_hub::listed_chats(&client, &workspace).len(), 1, "and one on the hub");
    let first = ui.active_chat();

    hub.advance_clock(1);
    ui.press("secondary-t");
    ui.wait("a second chat", |ui| ui.open_chats().len() == 2);
    let second = ui.open_chats()[1].clone();
    ui.wait("the second to show", |ui| ui.active_chat() == second);
    ui.press("ctrl-tab");
    ui.wait("the first chat, wrapping around", |ui| ui.active_chat() == first);
    ui.press("ctrl-shift-tab");
    ui.wait("the second chat, wrapping back", |ui| ui.active_chat() == second);
    ui.press("secondary-}");
    ui.wait("the first chat, with the bracket", |ui| ui.active_chat() == first);
    ui.press("secondary-{");
    ui.wait("the second chat, with the other bracket", |ui| ui.active_chat() == second);
    ui.press("secondary-w");
    ui.wait("the second chat to close", |ui| ui.open_chats() == [first.clone()]);
    ui.wait("the first chat to show", |ui| ui.active_chat() == first);

    // Wherever focus was, switching chats puts it back in the composer.
    hub.advance_clock(1);
    ui.press("secondary-t");
    ui.wait("a third chat", |ui| ui.open_chats().len() == 2);
    let third = ui.open_chats()[1].clone();
    ui.wait("the third to show", |ui| ui.active_chat() == third);
    ui.cx.update_window(ui.handle, |_, window, cx| window.blur(cx)).unwrap();
    ui.press("ctrl-tab");
    ui.wait("the first chat's composer, from the third", |ui| ui.active_chat() == first && ui.on("send"));
    ui.input("ready");
    assert_eq!(ui.composer_text(), "ready");

    ui.choose_model("model-picker", "Sonnet high");
    for list_first in [true, false] {
        open_two(&hub, &mut ui, list_first);
    }
    assert_eq!(ui.open_chats()[..2], [first, third], "they open after those there");
}

fn open_two(hub: &TestHub, ui: &mut Ui<'_>, list_first: bool) {
    const CREATE: &str = "Chats.create";
    let picked = (ModelName::named("sonnet"), Effort::High);
    ui.wait("Sonnet at High", |ui| {
        ui.chat_controls().is_some_and(|chat| {
            let choice = chat.composer_selection();
            (choice.model, choice.effort) == picked
        })
    });
    let before = ui.open_chats();
    let asked = hub.asked();
    let creates = asked.count(CREATE);
    let newest = || asked.last_input::<(ChatCreate,)>(CREATE).unwrap().0;
    hub.advance_clock(1);
    if list_first {
        let reply = hub.wire().hold_seven_replies(CREATE, Ok::<(), ChatRefusal>(()));
        ui.press_at_once(&["secondary-t", "secondary-t"]);
        ui.wait("the first request", |_| reply.held() == 1);
        // Apply the first request separately so its tab arrives before the reply.
        let first = newest();
        test_hub::block_on(async {
            let api = ChatsClient::new(hub.hub().seven_for_test("other", tokio::runtime::Handle::current()));
            api.create(first.clone()).await.unwrap().unwrap();
        });
        ui.wait("the first tab", |ui| ui.open_chats().contains(&first.id));
        reply.let_go();
    } else {
        let list = hub.wire().hold_seven_requests("Chats.list");
        crate::catching_up::connect_again(ui);
        ui.wait("the app to reconnect with tabs held back", |ui| ui.view().is_connected() && list.held() == 1);
        ui.press_at_once(&["secondary-t", "secondary-t"]);
        ui.wait("the last chat, ready before its tab", |ui| {
            asked.count(CREATE) == creates + 2 && ui.active_chat() == newest().id && ui.on("send")
        });
        assert_eq!(ui.open_chats(), before);
        list.let_go();
    }
    ui.wait("a chat for each press", |ui| ui.open_chats().len() == before.len() + 2);
    ui.wait("the last asked for to show", |ui| ui.active_chat() == newest().id);
    for id in &ui.open_chats()[before.len()..] {
        let chosen = hub.controls(id).agent.selection;
        assert_eq!((chosen.model, chosen.effort), picked, "list first: {list_first}");
    }
}

#[gpui_kit::test]
fn chats_keep_their_own_transcript_and_draft(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let [first, second] = [("msg-1", "from the first chat"), ("msg-2", "from the second chat")].map(|(id, answer)| {
        let prompt = format!("say:{answer}");
        let events = first_turn(user_prompt(&prompt), [text(id, answer), finished_turn(10, 0.01)]);
        let chat = hub.chat(&workspace, Turn::Idle, events);
        hub.set_title(&chat, Title::tidied(&prompt));
        chat
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the second answer and composer", |ui| {
        ui.assistant_text().contains("from the second") && ui.active_chat() == second && ui.on("send")
    });
    assert_ne!(first, second);
    assert_eq!(ui.composer_text(), "");
    assert!(!ui.assistant_text().contains("from the first"));

    ui.input("half typed");
    ui.show_chat(&first);
    ui.wait("the first answer", |ui| ui.assistant_text().contains("from the first"));
    assert_eq!(ui.composer_text(), "", "the draft belongs to the other chat");
    assert!(!ui.assistant_text().contains("from the second"));
    ui.show_chat_for_editing(&second);
    assert_eq!(ui.composer_text(), "half typed");
    ui.input(" more");
    assert_eq!(ui.composer_text(), "half typed more", "the composer has focus after switching");

    let pane = ui.pane().unwrap();
    let title = |ui: &Ui<'_>| ui.cx.read_entity(&pane, |p, _| p.chat().and_then(|s| s.meta.title.clone()));
    ui.wait("the second chat's title", |ui| title(ui) == Title::tidied("say:from the second chat"));
    ui.show_chat(&first);
    ui.wait("the first chat's title", |ui| title(ui) == Title::tidied("say:from the first chat"));
}

#[gpui_kit::test]
fn a_closed_chat_can_be_reopened_and_the_last_one_is_replaced(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        if turn.text() == "recall" {
            let seen = turn.history();
            turn.say(format!("I have seen: {}", seen.join(" | ")));
        } else {
            turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
        }
    });
    let client = hub.connect("test").unwrap();
    let workspace = ui.view().selected().cloned().unwrap();
    let first = ui.active_chat();
    ui.paste_text("say:keep this");
    ui.press("enter");
    ui.wait_idle_with("the answer", |text| text.contains("keep this"));

    ui.close_from_tab(&first);
    ui.wait("a replacement", |ui| ui.open_chats().len() == 1 && ui.open_chats()[0] != first);
    let replacement = ui.open_chats()[0].clone();
    ui.wait("it to show", |ui| ui.active_chat() == replacement && ui.transcript().is_some());
    assert_eq!(ui.assistant_text(), "");
    assert!(test_hub::chat_meta(&client, &first).closed_at_ms.is_some());

    ui.pick("closed-chats", 0);
    ui.wait("it to come back", |ui| ui.active_chat() == first && ui.assistant_text().contains("keep this"));
    assert_eq!(ui.open_chats().len(), 2);
    ui.paste_text("recall");
    ui.press("enter");
    ui.wait_idle_with("the agent to remember", |text| text.contains("I have seen: say:keep this"));
    assert_eq!(test_hub::listed_chats(&client, &workspace).len(), 2);
}

#[gpui_kit::test]
fn closing_a_chat_nothing_was_sent_in_leaves_nothing_to_reopen(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let client = hub.connect("test").unwrap();
    let workspace = ui.view().selected().cloned().unwrap();
    let first = ui.active_chat();
    hub.advance_clock(1);
    let second = ui.new_chat();
    hub.advance_clock(1);
    let third = ui.new_chat();
    ui.show_chat(&second);

    ui.close_from_tab(&second);

    ui.wait("it to go", |ui| ui.open_chats() == [first.clone(), third.clone()]);
    ui.wait("the chat after it to show", |ui| ui.active_chat() == third && ui.on("send"));
    assert_eq!(ui.view().latest_error(), None, "a chat that was deleted while it showed didn't fail to open");
    assert!(!ui.visible("closed-chats"), "there's nothing to reopen");
    let listed = || test_hub::listed_chats(&client, &workspace).into_iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(listed(), [first.clone(), third.clone()]);

    ui.close_from_tab(&first);
    ui.wait("the first to go", |ui| ui.open_chats() == [third.clone()]);
    ui.close_from_tab(&third);
    ui.wait("a new chat", |ui| ui.open_chats().len() == 1 && ui.open_chats()[0] != third);
    let replacement = ui.open_chats()[0].clone();
    ui.wait("it to show", |ui| ui.active_chat() == replacement);
    assert_eq!(listed(), [replacement]);
}

/// Pressing a tab's close button asks about that chat, without showing it.
#[gpui_kit::test]
fn closing_a_chat_thats_working_asks_first_and_its_tabs_button_closes_only_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let working = hub.chat(&workspace, Turn::Working, Vec::new());
    // Idle, but following a pull request, which closing it would stop.
    let showing = hub.chat(&workspace, Turn::Idle, Vec::new());
    let follow = Follow {
        chat_id: showing.clone(),
        workspace_id: workspace.clone(),
        told_by: ToldBy::Prompt,
        ..pull_request_wait("f")
    };
    hub.add_wait(&follow);
    hub.set_title(&showing, Title::tidied("Follow it"));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the selected chat", |ui| ui.transcript().is_some() && ui.active_chat() == showing);
    let close = |chat: &ChatId| SharedString::from(format!("close-chat-{chat}"));
    ui.hover(SharedString::from(format!("chat-{showing}")));
    assert!(ui.visible(close(&showing)), "the pointer is over the new tab");
    ui.hover("send");
    assert!(!ui.visible(close(&working)) && !ui.visible(close(&showing)), "not even the chat showing has one");
    ui.hover(SharedString::from(format!("chat-{working}")));
    assert!(ui.visible(close(&working)), "the pointer is over its tab");
    assert!(!ui.visible(close(&showing)), "only the tab under the pointer has one");

    ui.click(close(&working));

    let says = "Closing this chat could interrupt work. Its history stays.";
    let question = |title: &str| Some((format!("Close “{title}”?"), says.to_string()));
    ui.wait("the question", |ui| ui.asked() == question("Untitled"));
    assert_eq!(ui.active_chat(), showing, "pressing a tab's close button doesn't also show its chat");
    ui.click("close-chat-keep");
    ui.frame();
    assert_eq!(ui.open_chats(), [working.clone(), showing.clone()], "cancelling leaves it alone");
    let status =
        ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.chats().iter().find(|s| s.id == working).map(|s| s.work));
    assert_eq!(status, Some(protocol::client::chat_lists::Work::Working), "and working");
    let last = || asked.last_input::<(ChatId, bool)>("Chats.close");
    assert_eq!((asked.count("Chats.close"), last()), (1, Some((working.clone(), false))));

    let held = hub.wire().hold_seven_requests("Chats.close");
    ui.close_from_tab(&showing);
    ui.wait("the hub to be asked", |_| held.held() == 1);
    ui.click(SharedString::from(format!("chat-{working}")));
    ui.wait("the other chat", |ui| ui.active_chat() == working);
    held.let_go();
    ui.wait("the question for the chat that follows", |ui| ui.asked() == question("Follow it"));
    ui.click("close-chat-act");
    ui.wait("the hub to be told to close the chat asked about", |_| last() == Some((showing.clone(), true)));
    ui.wait("only it to close", |ui| ui.open_chats() == [working.clone()]);
    assert_eq!(ui.active_chat(), working);

    ui.close_from_tab(&working);

    ui.wait("the question again", |ui| ui.asked() == question("Untitled"));
    ui.click("close-chat-act");
    ui.wait("the hub to be told to close it anyway", |_| last() == Some((working.clone(), true)));
    hub.complete_stop(&working);
    ui.wait("it to close", |ui| !ui.open_chats().contains(&working));
}

#[gpui_kit::test]
fn whats_running_in_the_background_shows_until_it_finishes_and_closing_its_chat_meanwhile_asks(
    cx: &mut TestAppContext,
) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let bg = task(TaskKind::Command, "bg-1", "Run the tests");
    hub.set_tasks(&chat, vec![bg.clone()]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let line = SharedString::from(format!("background-{}", bg.id));

    ui.wait("its line", |ui| ui.has(line.clone()));
    assert!(ui.has("send") && !ui.has("stop"), "it takes a prompt");
    ui.press("secondary-.");
    let drain = ui.view().hub().drain_commands().unwrap();
    let mut finished = ui.cx.read(desktop::app_tasks).unwrap().submit(drain);
    ui.wait("commands after the shortcut", |_| finished.try_recv().is_ok());
    assert_eq!(hub.asked().count("ChatControls.stop"), 0, "between turns");
    ui.close_from_tab(&chat);
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("close-chat-keep");
    ui.frame();
    assert_eq!(ui.open_chats(), std::slice::from_ref(&chat), "cancelling leaves it open");

    hub.set_tasks(&chat, Vec::new());
    ui.wait("the background line to go", |ui| !ui.has(line.clone()));
}

fn left_a_command_and_a_monitor_going() -> TestHub {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let tasks =
        vec![task(TaskKind::Command, "toolu-1", "Run the tests"), task(TaskKind::Monitor, "toolu-2", "Watch the run")];
    let reply = "Both are going.";
    let events = first_turn(
        user_prompt("Run the tests, and watch the run"),
        [
            in_background("msg-1", "toolu-1", "cargo test", "Run the tests"),
            printed("toolu-1", "Command running in background."),
            monitor("msg-1", "toolu-2", "tail -f test.log", "Watch the run", Some(600_000)),
            said("toolu-2", "Monitor started."),
            EventBody::AgentTasks { tasks, stopped: Vec::new() },
            text("msg-2", reply),
            replied(reply, 5, 0.01),
        ],
    );
    hub.chat(&workspace, Turn::Idle, events);
    hub
}

#[gpui_kit::test]
fn pointing_at_a_background_tasks_line_says_whether_its_running_or_watching(cx: &mut TestAppContext) {
    let hub = left_a_command_and_a_monitor_going();
    let mut ui = Ui::open_on(cx, &hub);
    let line = |call: &str| SharedString::from(format!("background-task-{call}"));
    ui.wait("their lines", |ui| ui.has(line("toolu-1")) && ui.has(line("toolu-2")));
    assert!(!ui.has("tooltip-words"));

    for (call, said) in [("toolu-1", "Running in the background"), ("toolu-2", "Watching in the background")] {
        // The line can move as the rest of the chat is drawn.
        ui.wait(said, |ui| {
            ui.hover(line(call));
            ui.wait_out_a_tooltip();
            ui.shows_label("tooltip-words", said)
        });
    }
}

/// It stays where it is as it opens, so a second click where the pointer was closes it. The line that comes for the
/// next lot starts closed, since it's another line.
#[gpui_kit::test]
fn several_background_tasks_of_a_kind_share_a_line_that_opens_to_theirs(cx: &mut TestAppContext) {
    const SEVERAL: &str = "several/tasks/commands";
    let paragraphs = Vec::from_fn(80, |at| format!("Paragraph {at} of what was said before the tasks.")).join("\n\n");
    let events = first_turn(user_prompt("Run five commands"), [text("msg-1", &paragraphs), finished_turn(12, 0.04)]);
    let (hub, chat) = one_chat(Turn::Idle, events);
    let lot = |prefix: &str| Vec::from_fn(5, |at| task(TaskKind::Command, &format!("{prefix}-{at}"), "Run task"));
    let first_tasks = lot("first");
    let lines: Vec<_> = first_tasks.iter().map(|t| SharedString::from(format!("background-{}", t.id))).collect();
    hub.set_tasks(&chat, first_tasks);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let shown = |ui: &mut Ui<'_>, lines: &[SharedString]| lines.iter().filter(|line| ui.has((*line).clone())).count();

    ui.wait("their one line", |ui| ui.shows_label(SEVERAL, "5 commands"));
    assert_eq!(shown(&mut ui, &lines), 0, "closed, none has its own line");
    ui.wait("the turn's end", |ui| ui.events().iter().any(|e| matches!(e.body, EventBody::TurnEnded { .. })));

    let pointer = ui.bounds(SEVERAL).center();
    ui.click_at(pointer);
    ui.wait("each task's own line", |ui| shown(ui, &lines) == 5);
    ui.click_at(pointer);
    ui.wait("their lines to go, at a click where the pointer was", |ui| shown(ui, &lines) == 0);

    // Closing it brings the chat's end back down to the window's bottom, rather than leaving room under it.
    let closed_at_the_end = ui.bounds(SEVERAL);
    ui.click_at(pointer);
    ui.keep_to_the_end();
    ui.wait("each task's own line again", |ui| shown(ui, &lines) == 5);
    let higher_up = ui.bounds(SEVERAL);
    assert!(higher_up.top() < closed_at_the_end.top(), "the chat's end took the line up");
    ui.click_at(higher_up.center());
    ui.wait("their lines to go again", |ui| shown(ui, &lines) == 0);
    assert_eq!(ui.bounds(SEVERAL), closed_at_the_end, "the line came back down with the chat's end");
    ui.click_at(pointer);
    ui.wait("each task's own line, at a click where the line is", |ui| shown(ui, &lines) == 5);

    hub.set_tasks(&chat, Vec::new());
    ui.wait("them all to finish", |ui| ui.chat_status() == Some(ChatStatus::Idle) && !ui.has(SEVERAL));

    let second_tasks = lot("second");
    let second_lines: Vec<_> =
        second_tasks.iter().map(|t| SharedString::from(format!("background-{}", t.id))).collect();
    hub.set_tasks(&chat, second_tasks);

    ui.wait("the next lot's line", |ui| ui.shows_label(SEVERAL, "5 commands"));
    assert_eq!(shown(&mut ui, &second_lines), 0, "a line that came back starts closed");
}
