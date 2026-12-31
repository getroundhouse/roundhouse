#![cfg(test)]

use gpui_kit::{AppContext as _, TestAppContext};
use protocol::client::chat_lists::ChatList;
use protocol::client::chats::{ChatRefusal, ChatsClient};
use protocol::fixtures::chat_row;
use protocol::model::{Level, Reference, WorkspaceStatus};
use protocol::tail::{BlockKind, Tail, TailBlock, TailMessage};
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{TestHub, Turn};

use crate::support::{
    MORE_THAN_FIT, Ui, archive_elsewhere, one_chat, open_on_the_chat, project_row, sidebar_row, with_a_chat,
};

#[gpui_kit::test]
fn a_project_link_opens_the_sidebar_and_unfolds_the_project_without_leaving_the_chat(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, vec![user_prompt("Check the signals.")]);
    let home = hub.workspaces()[0].id.clone();
    let project = hub.project("timetables");
    let other = with_a_chat(&hub, &project, "changes");
    let link = protocol::link::Link::Project(project.clone());
    let start = hub.chat(&home, Turn::Idle, vec![user_prompt(&format!("[Timetables]({link})"))]);
    let mut ui = open_on_the_chat(cx, &hub, &start);
    ui.click(project_row(&project));
    assert!(!ui.has(sidebar_row(&other)));
    ui.click("toggle-sidebar");
    assert!(!ui.has(project_row(&project)));

    let chip = gpui_kit::SharedString::from(format!("chip/{link}/0"));
    ui.wait("the project link", |ui| ui.has(chip.clone()));
    ui.click(chip);
    ui.wait("the expanded project", |ui| ui.has(sidebar_row(&other)));
    assert_eq!(ui.active_chat(), start);
    assert_eq!(ui.cx.opened_url(), None);
}

#[gpui_kit::test]
fn a_project_link_scrolls_to_a_project_without_workspaces(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, vec![user_prompt("Check the signals.")]);
    let home = hub.workspaces()[0].id.clone();
    for i in 0..MORE_THAN_FIT {
        hub.project(&format!("track-{i}"));
    }
    let project = hub.project("yards");
    let link = protocol::link::Link::Project(project.clone());
    let start = hub.chat(&home, Turn::Idle, vec![user_prompt(&format!("[Yards]({link})"))]);
    let mut ui = open_on_the_chat(cx, &hub, &start);
    let chip = gpui_kit::SharedString::from(format!("chip/{link}/0"));
    ui.wait("the project link", |ui| ui.has(chip.clone()));
    assert!(!ui.has(project_row(&project)));
    ui.click(chip);
    ui.wait("the project in sight", |ui| ui.has(project_row(&project)));
    assert_eq!(ui.active_chat(), start);
}

#[gpui_kit::test]
fn a_workspace_link_opens_its_chat_and_a_chat_link_picks_the_named_tab(cx: &mut TestAppContext) {
    use protocol::link::Link;
    let (hub, target) = one_chat(Turn::Idle, vec![user_prompt("Check the signals.")]);
    let original = hub.workspaces()[0].id.clone();
    let second = hub.workspace(&hub.projects()[0].id, "timetable");
    let workspace = Link::Workspace(second.clone());
    let chat = Link::Chat(target.clone());
    let other = hub.chat(&second, Turn::Idle, vec![user_prompt(&format!("[Signals]({chat})"))]);
    let start = hub.chat(&original, Turn::Idle, vec![user_prompt(&format!("[Timetable]({workspace})"))]);
    let mut ui = open_on_the_chat(cx, &hub, &start);

    for (link, expected) in [(workspace, other), (chat, target)] {
        let chip = gpui_kit::SharedString::from(format!("chip/{link}/0"));
        ui.wait("the link", |ui| ui.has(chip.clone()));
        ui.click(chip);
        ui.wait("the destination chat", |ui| ui.transcript().is_some() && ui.active_chat() == expected);
        assert_eq!(ui.cx.opened_url(), None);
    }
}

#[gpui_kit::test]
fn links_to_archived_chats_and_workspaces_open_their_history_without_restoring_them(cx: &mut TestAppContext) {
    use protocol::link::Link;
    let hub = TestHub::new();
    let project = hub.project("signals");
    let old = hub.workspace(&project, "maple");
    let active = hub.workspace(&project, "oak");
    let workspace = Link::Workspace(old.clone());
    let back = Link::Workspace(active.clone());
    let closed = hub.chat(&old, Turn::Idle, vec![user_prompt(&format!("[Maple]({workspace})"))]);
    hub.close(&closed, 4);
    hub.chat(&old, Turn::Idle, vec![user_prompt(&format!("[Oak]({back})"))]);
    archive_elsewhere(&hub, &old);
    let chat = Link::Chat(closed.clone());
    let reply = text("reply", &format!("[Earlier discussion]({chat})"));
    let start = hub.chat(&active, Turn::Idle, vec![user_prompt("Where was this decided?"), reply]);
    let mut ui = open_on_the_chat(cx, &hub, &start);
    let chip = |link: &Link| gpui_kit::SharedString::from(format!("chip/{link}/0"));

    ui.wait("the reply's chat link", |ui| ui.has(chip(&chat)));
    ui.click(chip(&chat));
    ui.wait("the closed chat's history", |ui| ui.has("restore-workspace") && ui.has(chip(&workspace)));
    assert_eq!(ui.view().selected(), Some(&old));
    assert!(ui.pane().is_none());

    ui.click(chip(&workspace));
    ui.wait("the archive's most recent chat", |ui| ui.has("restore-workspace") && ui.has(chip(&back)));
    assert_eq!(ui.view().records().workspace(&old).unwrap().status, WorkspaceStatus::Archived);
    assert!(!hub.meta(&closed).is_open());
    assert_eq!(hub.asked().count("Workspaces.restore"), 0);
    assert_eq!(hub.asked().count("Chats.reopen"), 0);

    ui.click(chip(&back));
    ui.wait("the original chat", |ui| ui.pane().is_some() && ui.active_chat() == start);
}

#[gpui_kit::test]
fn a_proposal_chip_in_a_prompt_opens_the_named_proposal_in_another_chat(cx: &mut TestAppContext) {
    use spec_screens::proposal_chats as proposals;
    let link = protocol::link::Link::Proposal(proposals::ID.into());
    let (hub, chat) = one_chat(Turn::Idle, vec![user_prompt(&format!("[this decision]({link})"))]);
    let workspace = hub.workspaces()[0].id.clone();
    let other = hub.chat(&workspace, Turn::Idle, proposals::events());
    let mut proposal = proposals::proposal(&hub.chat_row(&other), vec![proposals::first(None)]);
    let id = proposal.id.clone();
    hub.add_proposal(&proposal);
    proposal.id = "later".into();
    proposal.created_at_ms += 1;
    proposal.current.call = None;
    proposal.current.proposed.title = "A different decision".into();
    hub.add_proposal(&proposal);
    hub.close(&other, 0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let chip = gpui_kit::SharedString::from(format!("chip/{link}/0"));
    ui.wait("just the proposal chip", |ui| ui.has(chip.clone()));
    assert!(ui.view().records().proposals(&other).is_empty());
    ui.click(chip);
    ui.wait("the linked proposal in the reopened chat", |ui| {
        ui.active_chat() == other
            && ui.pane().is_some_and(|pane| ui.cx.read_entity(&pane, |p, cx| p.proposal_tab(cx) == Some(id.clone())))
    });
    assert_eq!(ui.cx.opened_url(), None);
    ui.wait("the link behind the proposal to be released", |ui| ui.view().records().proposal_listing(&id).is_none());
}

#[gpui_kit::test]
fn a_broken_link_stays_here_for_roundhouse_and_opens_the_website_for_github(cx: &mut TestAppContext) {
    use protocol::model::{GithubRepositoryName, IssueNumber, ReferenceAsk};
    let url = "https://github.com/example/signals/issues/404";
    let reply = format!("[a chat](roundhouse://chat/lost) and [an issue]({url})");
    let (hub, chat) = one_chat(Turn::Idle, vec![user_prompt("Where?"), text("msg", &reply)]);
    hub.add_missing_reference(ReferenceAsk {
        repository: GithubRepositoryName::named("example/signals"),
        number: IssueNumber::try_from(404).unwrap(),
    });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let local = "chip/roundhouse://chat/lost/0";
    let issue = "reference/example/signals#404";
    ui.wait("both broken links", |ui| ui.has(local) && ui.has(issue));
    ui.click(local);
    assert_eq!(ui.active_chat(), chat);
    assert_eq!(ui.cx.opened_url(), None);
    ui.click(issue);
    assert_eq!(ui.cx.opened_url().as_deref(), Some(url));
}

#[gpui_kit::test]
fn a_link_inside_a_proposal_follows_only_while_visible_and_opens_a_different_workspace(cx: &mut TestAppContext) {
    use spec_screens::proposal_chats as proposals;
    let (hub, chat) = one_chat(Turn::Idle, proposals::events());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let second = hub.workspace(&hub.projects()[0].id, "timetable");
    let other = hub.chat(&second, Turn::Idle, proposals::events());
    let proposal = proposals::proposal(&hub.chat_row(&other), vec![proposals::first(None)]);
    hub.add_proposal(&proposal);
    let link = protocol::link::Link::Proposal(proposal.id.clone());
    let mut first = proposals::first(None);
    first.proposed.context = format!("[Timetable]({link})");
    let mut source = proposals::proposal(&hub.chat_row(&chat), vec![first]);
    source.id = "source".into();
    hub.add_proposal(&source);
    let chip = gpui_kit::SharedString::from(format!("chip/{link}/0"));
    ui.wait("the proposal tab", |ui| ui.has("show-proposal-tab"));
    ui.click("show-proposal-tab");
    ui.wait("its link to the other proposal", |ui| ui.has(chip.clone()));
    ui.activate_chat(&chat);
    ui.wait("the hidden proposal to release its chip", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_none()
    });
    ui.click("show-proposal-tab");
    ui.wait("the other proposal and its chat to be followed again", |ui| {
        ui.view().records().proposal_listing(&proposal.id).is_some()
            && ui.view().records().chat_reference(&other).is_some()
            && ui.has(chip.clone())
    });
    ui.click(chip);
    ui.wait("the proposal in the other workspace", |ui| {
        ui.pane().is_some_and(|pane| {
            ui.cx.read_entity(&pane, |p, cx| {
                p.workspace().id == second && p.proposal_tab(cx).as_ref() == Some(&proposal.id)
            })
        })
    });
    assert_eq!(ui.active_chat(), other);
}

fn issue() -> Reference {
    protocol::fixtures::issue("example/signals", 1, "Keep the signals' state on the hub")
}

/// The chat's first reply links to #1, and replies enough to be screens long come after it, so it's out of view at the
/// chat's end.
#[gpui_kit::test]
fn a_reference_is_shown_while_it_is_in_view_and_not_once_it_is_out_of_it(cx: &mut TestAppContext) {
    let mut events = first_turn(user_prompt("Where's the signal's state kept?"), []);
    events.push(text(
        "msg-1",
        "It's on the client for now, which [#1](https://github.com/example/signals/issues/1) is to change.",
    ));
    for i in 2..40 {
        events.push(text(&format!("msg-{i}"), &"The block ahead is clear, so the train goes on. ".repeat(8)));
    }
    events.push(replied("Done.", 9, 0.04));
    let (hub, chat) = one_chat(Turn::Idle, events);
    hub.add_reference(issue());
    let following = hub.following();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    let shows_it =
        move || following.any(|level| matches!(level, Level::Reference { reference } if reference.number.get() == 1));

    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(0);
        cx.notify();
    });
    ui.wait("#1 to be shown, in view", |_| shows_it());
    ui.wait("its chip", |ui| ui.has("reference/example/signals#1"));

    let last = ui.cx.read_entity(&transcript, |t, _| t.row_count() - 1);
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(last);
        cx.notify();
    });
    ui.wait("#1 to be shown no more, out of view", |_| !shows_it());
}

#[gpui_kit::test]
fn a_chat_behind_another_shows_none_of_its_chips(cx: &mut TestAppContext) {
    let reply = "It's on the client for now, which [#1](https://github.com/example/signals/issues/1) is to change.";
    let (hub, chat) = one_chat(Turn::Idle, vec![user_prompt("Where's it kept?"), text("msg-1", reply)]);
    let workspace = hub.workspaces()[0].id.clone();
    let other = hub.chat(&workspace, Turn::Idle, vec![user_prompt("Anything else?")]);
    hub.add_reference(issue());
    let following = hub.following();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let shows_it =
        move || following.any(|level| matches!(level, Level::Reference { reference } if reference.number.get() == 1));
    ui.wait("#1 to be shown", |_| shows_it());

    ui.activate_chat(&other);
    ui.wait("#1 to be shown no more, behind the other chat", |_| !shows_it());

    ui.activate_chat(&chat);
    ui.wait("#1 to be shown again, in front again", |_| shows_it());
}

#[gpui_kit::test]
fn a_click_on_a_chip_opens_its_link(cx: &mut TestAppContext) {
    let link = "https://github.com/example/signals/issues/1#issuecomment-9";
    let reply = format!("It's on the client for now, as [the issue]({link}) says.");
    let events = vec![user_prompt("Where's the signal's state kept?"), text("msg-1", &reply)];
    let (hub, chat) = one_chat(Turn::Idle, events);
    hub.add_reference(issue());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let chip = "reference/example/signals#1";

    ui.wait("the chip", |ui| ui.has(chip));
    ui.click(chip);

    assert_eq!(ui.cx.opened_url().as_deref(), Some(link));
}

#[gpui_kit::test]
fn a_reference_in_a_streaming_reply_is_drawn_as_a_chip_while_a_thought_stays_a_link(cx: &mut TestAppContext) {
    let thought_issue = protocol::fixtures::issue("example/signals", 2, "Check the interlocking table");
    let link = "https://github.com/example/signals/issues/1";
    let (hub, chat) = one_chat(Turn::Working, vec![user_prompt("Where's it kept?")]);
    hub.add_reference(issue());
    hub.add_reference(thought_issue);
    hub.set_tail(
        &chat,
        Tail {
            messages: vec![TailMessage {
                run: None,
                message_id: "msg-live".into(),
                subagent: None,
                blocks: vec![
                    TailBlock {
                        thinking_form: None,
                        index: 0,
                        kind: BlockKind::Thinking,
                        text: "Checking [#2](https://github.com/example/signals/issues/2).".into(),
                        tool_name: None,
                    },
                    TailBlock {
                        thinking_form: None,
                        index: 1,
                        kind: BlockKind::Text,
                        text: format!("Tracked in [#1]({link})."),
                        tool_name: None,
                    },
                ],
            }],
            ..Tail::default()
        },
    );
    let following = hub.following();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    ui.cx.update_entity(&transcript, |t, cx| t.set_thinking_open(true, cx));

    let chip = "reference/example/signals#1";
    ui.wait("the streaming reply's chip", |ui| ui.has(chip));
    assert!(
        following.any(|level| matches!(level, Level::Reference { reference } if reference.number.get() == 1)),
        "the tail's reference is followed on the hub"
    );
    assert!(!ui.has("reference/example/signals#2"), "a streaming thought's link stays a link");
    assert!(
        !following.any(|level| matches!(level, Level::Reference { reference } if reference.number.get() == 2)),
        "a streaming thought's link is not followed"
    );

    ui.click(chip);
    assert_eq!(ui.cx.opened_url().as_deref(), Some(link));
}

const REOPEN: &str = "Chats.reopen";

#[gpui_kit::test]
fn a_link_opens_or_reopens_its_chat_before_the_tabs_and_gives_way_once_its_deleted(cx: &mut TestAppContext) {
    let (hub, linked) = one_chat(Turn::Idle, Vec::new());
    let workspace = hub.meta(&linked).workspace_id;
    hub.close(&linked, 1);
    let listed = hub.chat(&workspace, Turn::Idle, Vec::new());
    // The first list lacks the linked chat, and nothing follows until a chat changes.
    let first = ChatList { workspace_id: workspace, chats: vec![chat_row(listed.as_str())] };
    let list = hub.wire().hold_seven_replies("Chats.list", first);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    let pane = ui.pane().unwrap();
    let go_to_it = |ui: &mut Ui<'_>| ui.cx.update_entity(&pane, |p, cx| p.go_to_chat(linked.clone(), None, cx));
    let says = |ui: &mut Ui<'_>, what: &str| {
        ui.wait(what, |ui| ui.view().latest_error().is_some_and(|error| error.starts_with(what)));
    };
    hub.wire().omit_next_seven(REOPEN);
    go_to_it(&mut ui);
    says(&mut ui, "Couldn't reopen the chat");
    go_to_it(&mut ui);
    ui.wait("the linked chat", |ui| ui.active_chat() == linked && ui.on("send"));
    list.let_go();
    ui.wait("the first tab", |ui| ui.open_chats() == std::slice::from_ref(&listed));
    assert_eq!(ui.active_chat(), linked);

    let other = hub.connect("phone").unwrap();
    other.send(|api: ChatsClient| api.close(linked.clone(), false)).wait().unwrap().unwrap();
    ui.wait("the chat that's left", |ui| ui.active_chat() == listed);
    go_to_it(&mut ui);
    says(&mut ui, "Couldn't open the chat");
    ui.wait("the chat that's left", |ui| ui.active_chat() == listed && ui.on("send"));
}

#[gpui_kit::test]
fn a_reopened_chat_waits_for_the_news_and_gives_way_if_it_has_closed_again(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let closed = hub.chat(&hub.workspaces()[0].id, Turn::Idle, Vec::new());
    hub.close(&closed, 1);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let reply = hub.wire().hold_seven_replies(REOPEN, Ok::<(), ChatRefusal>(()));
    ui.pick("closed-chats", 0);
    ui.wait("the request", |_| reply.held() == 1);
    reply.let_go();
    ui.wait_for_hub_work();
    ui.wait("the chat asked for", |ui| ui.active_chat() == closed);
    hub.close(&closed, 0);
    ui.wait("the chat that's left", |ui| ui.active_chat() == chat && ui.on("send"));
    assert_eq!(hub.asked().count(REOPEN), 1);
}
