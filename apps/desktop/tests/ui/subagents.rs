#![cfg(test)]

use desktop::workspace_pane::Showing;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Runs;
use protocol::event::{AgentTask, ContentBlock, EventBody, TaskKind};
use protocol::model::{
    FileContents, MessageId, SessionId, SessionStatus, SettledAt, Subagent, SubagentId, ToolUseId, WorktreeFiles,
};
use protocol::tail::{BlockKind, DeltaChange, StreamDelta};
use test_hub::events::{
    command, finished_turn, first_turn, launched, printed, replied, subagent, subagent_ended, subagent_started,
    subagents_listed, task, text, turn_ending_with, user_prompt, within,
};
use test_hub::{AgentGate, AgentTurn, TestHub};

use crate::menus::items;
use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

const AGENT_LINE: &str = "Look around";
const SUBAGENT_CALL: &str = "List what's here";
const COMMAND_LINE: &str = "Run";
/// What a subagent is for, too long for its line, so it gives way to the button there.
const LONG: &str = "Find every place in the crates that checks whether a signal shows Stop, and say what each one does";

pub(crate) fn showing(ui: &Ui<'_>) -> Showing {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.showing())
}

fn records_held(ui: &Ui<'_>, chat: &SessionId) -> usize {
    ui.view().feed().unwrap().snapshot().subagents(chat).len()
}

fn agent_call(ui: &Ui<'_>) -> Option<ToolUseId> {
    ui.events().iter().find_map(|event| match &event.body {
        EventBody::Assistant { blocks, .. } => blocks.iter().find_map(|block| match block {
            ContentBlock::Call { id, call: Call::Subagent(_) } => Some(id.clone()),
            _ => None,
        }),
        _ => None,
    })
}

fn subagent_delta(turn: &AgentTurn, message_id: &MessageId, subagent: &SubagentId, change: DeltaChange) {
    let delta =
        StreamDelta { run: Some(turn.run), message_id: message_id.clone(), subagent: Some(subagent.clone()), change };
    turn.delta(delta);
}

async fn run_subagent(turn: &mut AgentTurn, description: &str, gate: Option<&AgentGate>, after: Option<&str>) {
    let (call, msg) = (turn.next_id("toolu"), turn.next_id("msg"));
    let (subagent_id, prompt) = (SubagentId::from(format!("task_{call}")), format!("{description}."));
    turn.event(subagent(&msg, &call, "Explore", description, &prompt, Runs::Background));
    let listed = AgentTask { subagent: Some(subagent_id.clone()), ..task(TaskKind::Subagent, &call, description) };
    turn.event(EventBody::AgentTasks { tasks: vec![listed], stopped: Vec::new() });
    let mut started = subagent_started(&call, "Explore", description, &prompt);
    if let EventBody::SubagentStarted { subagent, .. } = &mut started {
        *subagent = Some(subagent_id.clone());
    }
    turn.event(started);
    turn.event(launched(&call));
    let (sub_msg, sub_call) = (turn.next_id("msg"), turn.next_id("toolu"));
    turn.event(within(subagent_id.as_str(), command(&sub_msg, &sub_call, "ls", Some(SUBAGENT_CALL))));
    turn.event(within(subagent_id.as_str(), printed(&sub_call, "README.md")));
    turn.event(EventBody::SubagentContext { subagent: subagent_id.clone(), tokens: 1_200 });
    let report_msg = MessageId::from(turn.next_id("msg"));
    let start = DeltaChange::BlockStart { index: 0, kind: BlockKind::Text, tool_name: None };
    subagent_delta(turn, &report_msg, &subagent_id, start);
    subagent_delta(turn, &report_msg, &subagent_id, DeltaChange::Text { index: 0, text: "There's ".into() });
    if let Some(gate) = gate {
        let _ = turn.wait(gate).await;
    }
    subagent_delta(turn, &report_msg, &subagent_id, DeltaChange::Text { index: 0, text: "a README here.".into() });
    turn.event(within(subagent_id.as_str(), text(report_msg.as_str(), "There's a README here.")));
    turn.event(subagent_ended(subagent_id.as_str(), "There's a README here.", 1_500));
    turn.event(EventBody::AgentTasks { tasks: Vec::new(), stopped: Vec::new() });
    if let Some(cmd) = after {
        let (cmd_msg, cmd_call) = (turn.next_id("msg"), turn.next_id("toolu"));
        turn.event(command(&cmd_msg, &cmd_call, cmd, None));
        turn.event(printed(&cmd_call, "after\n"));
    }
}

fn queue_subagent(hub: &TestHub, description: &'static str, gate: Option<AgentGate>, after: Option<&'static str>) {
    hub.queue_turn(move |mut turn| {
        let gate = gate.clone();
        async move {
            run_subagent(&mut turn, description, gate.as_ref(), after).await;
            turn.say("done");
        }
    });
}

fn bounds(ui: &mut Ui<'_>, id: impl Into<ElementId>) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let id = id.into();
    ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap()
}

#[gpui_kit::test]
fn a_finished_subagent_s_line_opens_its_tab_which_sits_after_the_file_tab_names_its_chat_and_closes_with_it(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let first = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.set_worktree(WorktreeFiles { paths: vec!["a.txt".into()], folders: Vec::new(), truncated: false });
    hub.set_worktree_file("a.txt", FileContents::Text { text: "one\n".into(), version: None });
    let mut ui = open_on_the_chat(cx, &hub, &first);
    let open = the_button_on_a_finished_subagent_s_line(&hub, &mut ui);

    ui.click(open.clone());

    ui.wait("the subagent's work", |ui| ui.labelled(SUBAGENT_CALL).len() == 1);
    assert_eq!(showing(&ui), Showing::Subagent);
    assert!(ui.has("show-subagent-tab"));
    assert_eq!(items(&ui, "File")[5], "Close Subagent Tab", "⌘W closes the tab, not the chat behind it");
    let second = the_band_names_the_chat_and_shows_it(&mut ui, &first);
    the_tab_sits_after_the_file_tab_and_cmd_w_closes_it(&mut ui, &first, &second);
    // With the file tab, the subagent tab and the other chat's beside it, the first chat's close button can't be seen:
    // the window opens 1,320 px wide, which leaves the row of tabs 546 px beside both sidebars, and a tab is 200 px,
    // so the third is cut off before its close button, which scrolling the row would bring into view.
    ui.hover("show-file-tab");
    ui.click("close-file-tab");

    ui.click(open);
    ui.wait("the subagent tab, again", |ui| ui.has("show-subagent-tab"));
    ui.close_from_tab(&first);
    // Its tab goes with the chat's, so it's whether it's still open that says it closed.
    ui.wait("the subagent tab to close with its chat", |ui| {
        ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.subagent_tab().is_none())
    });
    assert_eq!(showing(&ui), Showing::Chat);
    // The app lets go of them once it has stopped following the chat, which comes after its tabs close.
    ui.wait("its subagents' records to go with it", |ui| records_held(ui, &first) == 0);
}

fn the_button_on_a_finished_subagent_s_line(hub: &TestHub, ui: &mut Ui<'_>) -> SharedString {
    queue_subagent(hub, AGENT_LINE, None, Some("echo after"));
    ui.paste_text("run subagent");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));
    let call = agent_call(ui).expect("the agent's call that started the subagent");
    let open = SharedString::from(format!("open-subagent/{call}"));
    ui.wait("the button that opens the subagent tab", |ui| ui.has(open.clone()));

    ui.click_labelled(AGENT_LINE, 0);
    assert!(ui.labelled(SUBAGENT_CALL).is_empty(), "the subagent's call isn't in the chat");
    ui.click_labelled(AGENT_LINE, 0);
    ui.cx.update_window(ui.handle, |_, window, cx| window.hover("send", cx)).unwrap();
    ui.frame();

    let shown = ui.cx.update_window(ui.handle, |_, window, _| window.find(open.clone()).visible()).unwrap();
    assert!(shown, "the button shows with the call closed and the pointer elsewhere");
    open
}

fn the_band_names_the_chat_and_shows_it(ui: &mut Ui<'_>, chat: &SessionId) -> SessionId {
    let before = ui.open_chats();
    ui.press("secondary-t");
    ui.wait("the new chat", |ui| ui.open_chats().len() > before.len() && ui.transcript().is_some());
    let other = ui.open_chats().into_iter().find(|id| !before.contains(id)).unwrap();
    ui.wait("the new chat to show", |ui| ui.active_chat() == other);
    // The last chat wraps around to it.
    ui.press("ctrl-tab");
    assert_eq!((showing(ui), ui.active_chat()), (Showing::Subagent, other.clone()), "from the other chat");
    // The chat may be titled while the band shows, so it's the title it has now.
    ui.wait("the band to name the chat whose subagent it shows", |ui| {
        let sessions = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.sessions().to_vec());
        let title = sessions.iter().find(|s| s.id == *chat).unwrap().title.clone();
        ui.shows_label("subagent-band-chat", title.as_deref().unwrap_or("Untitled"))
    });

    ui.click("subagent-band-chat");

    assert_eq!((showing(ui), ui.active_chat()), (Showing::Chat, chat.clone()), "the band shows its chat");
    other
}

fn the_tab_sits_after_the_file_tab_and_cmd_w_closes_it(ui: &mut Ui<'_>, first: &SessionId, second: &SessionId) {
    ui.wait("the file, in All files", |ui| ui.has("all-file-a.txt"));
    ui.click("all-file-a.txt");
    ui.wait("the file tab", |ui| showing(ui) == Showing::File);
    let left = |ui: &mut Ui<'_>, id: String| {
        ui.frame();
        bounds(ui, SharedString::from(id)).left()
    };

    let lefts = [
        left(ui, "show-file-tab".into()),
        left(ui, "show-subagent-tab".into()),
        left(ui, format!("chat-{first}")),
        left(ui, format!("chat-{second}")),
    ];
    assert!(lefts.is_sorted(), "the file tab, the subagent tab, then the chats, left to right: {lefts:?}");
    let at = |ui: &Ui<'_>| (showing(ui), ui.active_chat());
    ui.press("ctrl-tab");
    assert_eq!(showing(ui), Showing::Subagent, "just after the file tab");
    ui.press("ctrl-tab");
    assert_eq!(at(ui), (Showing::Chat, first.clone()), "the first chat after it");
    ui.press("ctrl-tab");
    assert_eq!(at(ui), (Showing::Chat, second.clone()));
    ui.press("ctrl-tab");
    assert_eq!(showing(ui), Showing::File, "the last chat wraps around to the file tab");
    ui.press("ctrl-shift-tab");
    assert_eq!(at(ui), (Showing::Chat, second.clone()), "and goes back");
    ui.show_chat(first);
    ui.press("ctrl-shift-tab");
    assert_eq!(showing(ui), Showing::Subagent, "just before the first chat");
    ui.press("secondary-w");

    assert_eq!(showing(ui), Showing::Chat, "Cmd-W closes the subagent tab");
    assert!(!ui.has("show-subagent-tab"));
    assert_eq!(ui.open_chats(), [first.clone(), second.clone()], "the chats stay open");
}

#[gpui_kit::test]
fn a_long_title_gives_way_to_the_button_a_prompt_after_is_in_the_outline_at_its_row_and_archiving_lets_go(
    cx: &mut TestAppContext,
) {
    let call = "toolu-sub-1";
    let mut events = first_turn(
        user_prompt("run subagent"),
        [
            subagent("m1", call, "Explore", LONG, "Look around", Runs::Background),
            launched(call),
            subagent_started(call, "Explore", LONG, "Look around"),
            subagents_listed(&[(call, LONG)]),
            within(call, command("sm1", "toolu-c1", "ls", Some(SUBAGENT_CALL))),
            within(call, printed("toolu-c1", "README.md")),
            subagent_ended(call, "Found README.md.", 1_000),
            text("m2", "done"),
            replied("done", 2, 0.01),
        ],
    );
    turn_ending_with(&mut events, user_prompt("say:after it"), [text("m3", "after it")], replied("after it", 1, 0.01));
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let open = SharedString::from(format!("open-subagent/{call}"));
    ui.wait("the button that opens the subagent tab", |ui| ui.has(open.clone()));
    let line = ui.labelled(LONG)[0].bounds();
    let button = bounds(&mut ui, open);
    assert!(
        button.right() <= line.right(),
        "the button, to {:?}, is on its line, to {:?}",
        button.right(),
        line.right()
    );
    ui.click_labelled(LONG, 0);
    let prompts: Vec<_> =
        ui.events().into_iter().filter(|e| matches!(e.body, EventBody::UserPrompt { .. })).map(|e| e.seq).collect();
    let transcript = ui.transcript().unwrap();
    let took = |event: &protocol::event::SessionEvent| SettledAt::of(event).is_some_and(|(p, _)| p == prompts[1]);
    let row = ui.cx.read_entity(&transcript, |t, _| {
        (0..t.row_count()).find_map(|row| t.event_at(row).filter(took).map(|event| (row, event.seq)))
    });
    let (row, seq) = row.expect("the row that took the second prompt");
    let tick = |row: usize| SharedString::from(format!("outline-tick/{row}"));

    // Before the row of its `seq`, since the subagent's events come before it in the whole log.
    let by_seq = usize::try_from(seq.get()).unwrap() - 1;
    assert!(row < by_seq, "row {row}, and {by_seq} by its seq");
    ui.wait("the outline", |ui| ui.has("outline"));
    assert!(ui.has(tick(row)), "its tick is at the row it's drawn in");
    let workspace = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.workspace().id.clone());
    assert_eq!(records_held(&ui, &chat), 1);
    // This test's hold on the chat's transcript, which would keep it, and what it follows, past its pane.
    drop(transcript);

    hub.update_workspace(&workspace, |w| w.status = protocol::model::WorkspaceStatus::Archived);

    ui.wait("its pane to go", |ui| !ui.view().panes.contains_key(&workspace));
    ui.wait("an archived workspace's chats to let go of their subagents' records", |ui| records_held(ui, &chat) == 0);
}

#[gpui_kit::test]
fn a_subagent_tab_opened_by_its_call_names_it_as_its_record_does_and_draws_what_it_is_still_writing(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui) = scripted_workspace(cx);
    let chat = ui.active_chat();
    let done = hub.gate();
    queue_subagent(&hub, AGENT_LINE, Some(done.clone()), None);
    ui.paste_text(AGENT_LINE);
    ui.press("enter");
    ui.wait("the agent's call that starts the subagent", |ui| agent_call(ui).is_some());
    let call = agent_call(&ui).unwrap();
    let pane = ui.pane().unwrap();
    let by_call = SubagentId::of_call(&call);
    ui.cx.update(|cx| pane.update(cx, |p, cx| p.open_subagent_tab(chat.clone(), by_call.clone(), "?".into(), cx)));

    let recorded = |ui: &Ui<'_>| {
        let view = ui.view();
        view.records()
            .subagents(&chat)
            .iter()
            .find(|subagent| subagent.call == call)
            .map(|subagent| subagent.id.clone())
    };
    ui.wait("the subagent's record", |ui| recorded(ui).is_some());
    let id = recorded(&ui).unwrap();
    assert_ne!(id, by_call, "a subagent named by its call can't tell the two apart");
    ui.wait("the tab, named as the record names it", |ui| {
        ui.cx.read_entity(&pane, |p, _| p.subagent_tab() == Some(&id))
    });
    ui.wait("what it was asked, from its record", |ui| ui.has(format!("prompt/call/{call}")));
    let tab = ui.cx.read_entity(&pane, |p, _| p.subagent_transcript()).unwrap();
    let drawn =
        |ui: &Ui<'_>, text: &str| ui.cx.read_entity(&tab, |t, _| t.kept_texts()).iter().any(|kept| kept == text);
    // The first piece of its report, which it holds the rest of until the gate opens.
    ui.wait("what it's still writing", |ui| drawn(ui, "There's "));
    done.open();

    ui.wait("its report, recorded", |ui| drawn(ui, "There's a README here."));
    ui.wait("the subagent's work, in its tab", |ui| ui.labelled(SUBAGENT_CALL).len() == 1);
}

#[gpui_kit::test]
fn a_working_subagent_s_line_opens_its_tab_and_its_call_opened_meanwhile_makes_room_for_its_report(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui) = scripted_workspace(cx);
    let chat = ui.active_chat();
    let done = hub.gate();
    queue_subagent(&hub, LONG, Some(done.clone()), Some("echo after"));
    ui.paste_text(LONG);
    ui.press("enter");
    let named = || {
        let tasks = hub.session(&chat).unwrap().background_tasks;
        tasks.into_iter().find_map(|task| task.subagent.is_some().then_some(task.id))
    };
    ui.wait("its task to name its subagent", |_| named().is_some());
    let task = named().unwrap();
    let open = SharedString::from(format!("background-open/{task}"));
    // And its call's line, since the line in the background follows the session's record, which can come before the
    // call's row is taken in. The background line has the same label, so it's found as the only call.
    ui.wait("the button on its line, and its call's line", |ui| ui.has(open.clone()) && ui.shown("call/").len() == 1);

    let (button, words) = (bounds(&mut ui, open.clone()), bounds(&mut ui, format!("background-text/{task}")));
    let Some(ElementId::Name(its_call)) = ui.shown("call/").pop() else { panic!("its call's line has a name") };
    let its_call_line = bounds(&mut ui, its_call.clone());
    assert!(words.right() <= button.left(), "what it's for, to {:?}, ends before the button", words.right());
    assert!(button.right() <= its_call_line.right(), "the button, to {:?}, is in the column", button.right());
    ui.click(its_call);
    ui.wait("the call to open", |ui| ui.labelled(LONG).iter().any(|line| line.expanded() == Some(true)));
    ui.click(open);

    ui.wait("the subagent tab", |ui| showing(ui) == Showing::Subagent);
    ui.wait("the subagent's work, in its tab", |ui| ui.labelled(SUBAGENT_CALL).len() == 1);
    ui.show_chat(&chat);
    ui.wait("the chat", |ui| showing(ui) == Showing::Chat);
    done.open();
    ui.wait_idle_with("the turn to finish", |text| text.contains("done"));

    ui.wait("its report", |ui| ui.shown("report/").len() == 1);
    let report = ui.shown("report/").remove(0);
    let (report, after) = (bounds(&mut ui, report).bottom(), ui.labelled(COMMAND_LINE)[0].bounds().top());
    assert!(report <= after, "what came after is below the report: {report:?} {after:?}");
    assert!(ui.labelled(SUBAGENT_CALL).is_empty(), "its newest call shows only while it works");
}

/// The record is at a revision past the hub's, as one the feed sends is, so the session's records the tab's
/// subscription lists, which lack it, don't take it back.
#[gpui_kit::test]
fn a_subagent_tab_opened_before_its_record_comes_is_named_as_the_record_names_it_once_it_does(cx: &mut TestAppContext) {
    let call = "toolu-agent";
    let events = first_turn(
        user_prompt("Look around"),
        [
            subagent("msg-1", call, "Explore", AGENT_LINE, "Look around.", Runs::Background),
            launched(call),
            finished_turn(4, 0.01),
        ],
    );
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let pane = ui.pane().unwrap();
    let by_call = SubagentId::of_call(&call.into());
    ui.cx.update_entity(&pane, |p, cx| p.open_subagent_tab(chat.clone(), by_call, AGENT_LINE.into(), cx));
    ui.wait("the tab, named by its call", |ui| !ui.labelled(&format!("Subagent: {AGENT_LINE}")).is_empty());
    let id = SubagentId::from("agent-a1b2");
    let recorded = "Look around the crates";
    let record = Subagent {
        session_id: chat.clone(),
        id: id.clone(),
        description: Some(recorded.to_string()),
        ..protocol::fixtures::subagent(call)
    };

    hub.add_subagent(&record);

    ui.wait("the tab, named as the record names it", |ui| {
        ui.cx.read_entity(&pane, |p, _| p.subagent_tab() == Some(&id))
    });
    assert!(!ui.labelled(&format!("Subagent: {recorded}")).is_empty(), "called what the record says it's for");
}
