//! Only the app decides how background tasks show, so a fake hub will do.

#![cfg(test)]

use gpui_kit::{SharedString, TestAppContext};
use protocol::capability::calls::call::Runs;
use protocol::event::{AgentTask, EventBody, TaskKind};
use test_hub::Turn;
use test_hub::events::{
    first_turn, launched, part_of, replied, subagent, subagent_started, task, text, undescribed, user_prompt,
};

use crate::support::{one_chat, open_on_the_chat};

const AGENT: &str = "toolu-1";
const SCRIPT: &str = "python3 - <<'EOF'\nprint('done')\nEOF";

fn left_going(tasks: Vec<AgentTask>) -> Vec<EventBody> {
    let mut listed = vec![task(TaskKind::Subagent, AGENT, "Move the points")];
    listed.extend(tasks);
    first_turn(
        user_prompt("Move the points"),
        [
            subagent("msg-1", AGENT, "Explore", "Move the points", "Move them.", Runs::Background),
            subagent_started(AGENT, "Explore", "Move the points", "Move them."),
            launched(AGENT),
            EventBody::AgentTasks { tasks: listed, stopped: Vec::new() },
            text("msg-2", "It's going."),
            replied("It's going.", 5, 0.01),
        ],
    )
}

fn line(call: &str) -> SharedString {
    SharedString::from(format!("background-task-{call}"))
}

fn words(call: &str) -> SharedString {
    SharedString::from(format!("background-text/task-{call}"))
}

#[gpui_kit::test]
fn what_a_subagent_has_in_the_background_shows_in_its_tab_until_it_ends_and_then_in_the_chat(cx: &mut TestAppContext) {
    let theirs = part_of(AGENT, undescribed("theirs", SCRIPT));
    let own = task(TaskKind::Command, "own", "Run the tests");
    let (hub, chat) = one_chat(Turn::Idle, left_going(vec![theirs.clone(), own]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the agent's own lines", |ui| ui.has(line(AGENT)) && ui.has(line("own")));
    assert!(!ui.has(line("theirs")), "a subagent's isn't in the chat");
    ui.click(SharedString::from(format!("background-open/task-{AGENT}")));
    ui.wait("the subagent's line, in its tab", |ui| ui.shows_label(&words("theirs"), "Run python3 - <<'EOF'"));
    assert!(!ui.has(line("own")) && !ui.has(line(AGENT)), "and the agent's aren't in the tab");

    // The tasks can change before the subagent's record says it ended.
    let left = AgentTask { part_of: None, ..theirs };
    let mut tasks = hub.background(&chat).tasks;
    tasks.retain(|task| task.part_of.is_none());
    tasks.push(left);
    hub.set_tasks(&chat, tasks);

    ui.wait("its line to go from the tab", |ui| !ui.has(line("theirs")));
    ui.show_chat(&chat);
    ui.wait("its line, in the chat", |ui| ui.has(line("theirs")));
}

/// One recorded before tasks said their commands gives the whole of it as what it's for.
#[gpui_kit::test]
fn a_background_tasks_line_is_one_line_however_many_its_command_is_on(cx: &mut TestAppContext) {
    let tasks = vec![
        task(TaskKind::Command, "said", "Run the tests"),
        undescribed("unsaid", SCRIPT),
        task(TaskKind::Command, "before", SCRIPT),
    ];
    let (hub, chat) = one_chat(Turn::Idle, left_going(tasks));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("their lines", |ui| ["said", "unsaid", "before"].into_iter().all(|call| ui.has(line(call))));

    assert!(ui.shows_label(&words("unsaid"), "Run python3 - <<'EOF'"));
    assert!(ui.shows_label(&words("before"), "python3 - <<'EOF' print('done') EOF"));
    let each = [AGENT, "said", "unsaid", "before"].map(|call| ui.bounds(words(call)));
    for pair in each.windows(2) {
        assert!(pair[0].bottom() <= pair[1].top(), "a line over the next: {pair:?}");
    }
}

#[gpui_kit::test]
fn refreshing_the_list_neither_postpones_nor_hides_a_running_command(cx: &mut TestAppContext) {
    use std::time::Duration;

    use protocol::event::InferredCommand;

    let (hub, chat) = one_chat(Turn::Working, vec![]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let build = AgentTask {
        inferred_command: Some(InferredCommand { elapsed_ms: 500 }),
        ..undescribed("build", "cargo build")
    };
    ui.cx.update(|cx| look::hold_still(test_hub::NOW_MS + 60_000, cx));
    hub.set_tasks(&chat, vec![build.clone(), undescribed("server", "npm start")]);
    ui.wait("the explicit command", |ui| ui.has(line("server")));
    assert!(!ui.has(line("build")));

    ui.cx.executor().advance_clock(Duration::from_millis(999));
    ui.cx.update(|cx| look::hold_still(test_hub::NOW_MS - 60_000, cx));
    hub.set_tasks(&chat, vec![build.clone()]);
    ui.wait("the server to finish", |ui| !ui.has(line("server")));
    assert!(!ui.has(line("build")));
    ui.cx.executor().advance_clock(Duration::from_millis(1));
    ui.frame();
    assert!(ui.has(line("build")));

    hub.set_tasks(&chat, vec![build, undescribed("tests", "cargo test")]);
    ui.wait("the new command", |ui| ui.has(line("tests")));
    assert!(ui.has(line("build")));
}
