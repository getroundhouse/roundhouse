#![cfg(test)]

use gpui_kit::{BackGesturePhase, Edges, ElementId, TestAppContext, TouchPhase, point, px, size};
use protocol::model::SessionStatus;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace, id};

fn swipe(phone: &mut Phone, from: (f32, f32), to: (f32, f32)) {
    swipe_until(phone, from, to, TouchPhase::Ended);
}

fn swipe_until(phone: &mut Phone, from: (f32, f32), to: (f32, f32), ends: TouchPhase) {
    phone.frame();
    phone.touch(TouchPhase::Started, point(px(from.0), px(from.1)));
    let end = point(px(to.0), px(to.1));
    phone.touch(TouchPhase::Moved, end);
    phone.frame();
    phone.touch(ends, end);
    phone.frame();
}

#[gpui_kit::test]
fn a_single_swipe_stops_at_the_drawer_and_the_strip_keeps_the_chat(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let chat = hub.chat(&workspace.id, SessionStatus::Idle, Vec::new());
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.type_into("composer", "still writing");
    swipe(&mut phone, (44.0, 362.0), (401.0, 362.0));
    assert!(phone.has("return-to-chat"));
    phone.tap("return-to-chat");
    assert!(!phone.has("drawer-back"));
    assert_eq!(phone.typed(), "still writing");
    phone.tap("back");
    swipe(&mut phone, (350.0, 365.0), (70.0, 365.0));
    assert!(!phone.has("drawer-back"));
    assert_eq!(phone.chat_shown(), Some(chat));
    phone.tap("back");
    swipe(&mut phone, (340.0, 30.0), (399.0, 30.0));
    assert!(phone.has("return-to-chat"), "a swipe above the card leaves it in place");
    swipe(&mut phone, (340.0, 365.0), (399.0, 365.0));
    assert!(phone.has("workspaces"));
    assert!(!phone.has("composer"));
}

#[gpui_kit::test]
fn the_chat_and_drawer_follow_the_safe_area_when_the_status_bar_moves(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.wait("a connection", |p| p.is_connected());

    let closed = Edges { right: px(84.0), bottom: px(34.0), ..Edges::default() };
    phone.cx.update(|cx| mobile::the_safe_area_is(closed, cx));
    phone.cx.simulate_window_resize(phone.handle, size(px(466.0), px(678.0)));
    let right = px(466.0) - closed.right;
    assert!(phone.bounds("new-workspace").right() <= right);
    assert!(phone.bounds("workspace-search").right() <= right);
    phone.open_chat(&workspace);
    phone.type_into("composer", "still writing");
    assert!(phone.bounds("send").right() <= right);
    phone.tap("back");
    let strip = phone.bounds("return-to-chat");
    assert_eq!(strip.right(), right);
    assert!(strip.size.width >= px(44.0));
    assert!(phone.bounds("new-workspace").right() <= strip.left());

    let turned = Edges { left: px(84.0), bottom: px(34.0), ..Edges::default() };
    phone.cx.update(|cx| mobile::the_safe_area_is(turned, cx));
    phone.cx.simulate_window_resize(phone.handle, size(px(951.0), px(669.0)));
    assert!(phone.bounds("drawer-back").left() >= turned.left);
    assert_eq!(phone.bounds("return-to-chat").right(), px(951.0));
    phone.tap("return-to-chat");
    assert!(phone.bounds("back").left() >= turned.left);
    assert!(phone.bounds("composer-menu").left() >= turned.left);
    assert_eq!(phone.typed(), "still writing");
    assert!(phone.swipe_back(BackGesturePhase::Committed));
    assert!(phone.has("drawer-back"));

    phone.cx.update(|cx| mobile::the_safe_area_is(closed, cx));
    phone.cx.simulate_window_resize(phone.handle, size(px(466.0), px(678.0)));
    assert_eq!(phone.bounds("return-to-chat"), strip);
    swipe(&mut phone, (330.0, 365.0), (378.0, 365.0));
    assert!(!phone.has("composer"), "a swipe on the visible strip closes the chat");
}

#[gpui_kit::test]
fn pulling_down_finds_other_projects_and_cancel_returns_to_the_drawer(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let other = hub.workspace(&hub.project("library"), "paperback");
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap("back");
    swipe(&mut phone, (136.0, 240.0), (136.0, 358.0));
    assert!(phone.has("quick-new"));
    phone.type_text("PAPER");
    let result = id(&format!("result-{other}"));
    assert!(phone.has(result.clone()));
    assert!(!phone.has(id(&format!("result-{}", workspace.id))));
    phone.tap("cancel-search");
    assert!(phone.has("return-to-chat"));
    phone.tap("drawer-back");
    phone.tap("workspace-search");
    assert!(phone.has("quick-settings"));
    phone.type_text("paper");
    phone.tap(result);
    phone.wait("the other workspace", |p| p.chat_title().as_deref() == Some("paperback"));
    assert!(!phone.has("return-to-chat"));
}

#[gpui_kit::test]
fn both_ways_home_keep_the_list_where_it_was_scrolled(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let more = hub.project("zebra");
    for n in 0..45 {
        hub.workspace(&more, &format!("book-{n}"));
    }
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap("back");
    let first = id(&format!("workspace-{}", workspace.id));
    assert!(phone.has(first.clone()));
    swipe(&mut phone, (160.0, 740.0), (160.0, 240.0));
    let scrolled = phone.bounds(first.clone()).origin.y;
    assert!(scrolled < px(0.0));

    phone.tap("return-to-chat");
    phone.tap("back");
    assert_eq!(phone.bounds(first.clone()).origin.y, scrolled);
    phone.tap("workspace-search");
    assert!(phone.has("cancel-search"));
    phone.tap("cancel-search");
    phone.tap("drawer-back");
    assert_eq!(phone.bounds(first.clone()).origin.y, scrolled);
    phone.type_into("workspace-search", "ledger");
    phone.tap(id(&format!("result-{}", workspace.id)));
    phone.tap("back");
    swipe(&mut phone, (340.0, 365.0), (398.0, 365.0));
    assert!(!phone.has("return-to-chat"));
    assert_eq!(phone.bounds(first).origin.y, scrolled);
}

#[gpui_kit::test]
fn the_chat_follows_the_finger_and_an_interrupted_swipe_goes_back(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.cx.update(|cx| {
        cx.set_reduce_motion(false);
        let safe = gpui_kit::Edges { top: px(62.0), bottom: px(34.0), ..Default::default() };
        mobile::the_safe_area_is(safe, cx);
    });
    phone.open_chat(&workspace);
    phone.cx.executor().advance_clock(look::motion::PANEL);
    let full = phone.bounds("composer");
    let x = full.origin.x;
    phone.touch(TouchPhase::Started, point(px(104.0), px(345.0)));
    phone.touch(TouchPhase::Moved, point(px(210.0), px(345.0)));
    let moving = phone.bounds("composer");
    assert_eq!(moving.origin.x, x + px(106.0));
    assert!(moving.origin.y < full.origin.y);
    assert_eq!(moving.size.width, full.size.width);
    phone.touch(TouchPhase::Moved, point(px(260.0), px(345.0)));
    assert_eq!(phone.bounds("composer").origin.x, x + px(156.0));
    phone.touch(TouchPhase::Cancelled, point(px(260.0), px(345.0)));
    phone.cx.executor().advance_clock(look::motion::PANEL);
    assert_eq!(phone.bounds("composer"), full);
    assert!(!phone.has("workspaces"));
    swipe(&mut phone, (35.0, 345.0), (400.0, 345.0));
    phone.cx.executor().advance_clock(look::motion::PANEL);
    let strip = phone.bounds("return-to-chat");
    assert!(strip.size.width >= px(44.0));
    assert!(strip.top() > px(0.0) && strip.bottom() < px(874.0));
    assert!(phone.bounds("composer").origin.y < moving.origin.y);
    swipe(&mut phone, (230.0, 345.0), (70.0, 345.0));
    phone.cx.executor().advance_clock(look::motion::PANEL);
    assert_eq!(phone.bounds("composer"), full);
}

#[gpui_kit::test]
fn a_reply_that_arrives_behind_the_drawer_is_read_on_return(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let chat = phone.chat_shown().unwrap();
    let later = hub.hold_turn_then_say("Done.");
    phone.send("Start");
    phone.tap("back");
    later.open();
    phone.wait("the reply behind the drawer", |p| p.shown_record().is_some_and(|chat| chat.has_reply()));
    assert!(hub.session(&chat).unwrap().unread());
    phone.tap("return-to-chat");
    phone.wait("the reply to be read", |_| !hub.session(&chat).unwrap().unread());
}

#[gpui_kit::test]
fn returning_after_search_preserves_the_message_in_view(cx: &mut TestAppContext) {
    use gpui_kit::AppContext as _;
    use mobile::MobileApp;
    use test_hub::events::{first_turn, text, user_prompt};

    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let replies = (0..60).map(|i| text(&format!("part-{i}"), "One more stop on the route.\n\n"));
    hub.chat(&workspace.id, SessionStatus::Idle, first_turn(user_prompt("Explain the route"), replies));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the route", |p| p.assistant_text().contains("One more stop"));
    let at = |p: &Phone<'_>| {
        let t = p.cx.read_entity(&p.app, MobileApp::transcript).unwrap();
        p.cx.read_entity(&t, |t, _| t.list().scrolled())
    };
    let latest = at(&phone);
    swipe(&mut phone, (160.0, 278.0), (160.0, 611.0));
    let reading = at(&phone);
    assert!(reading < latest);
    swipe(&mut phone, (76.0, 346.0), (375.0, 346.0));
    assert!(phone.has("return-to-chat"));
    phone.type_into("workspace-search", "ledger");
    phone.tap("cancel-search");
    phone.tap("return-to-chat");
    assert_eq!(at(&phone), reading);
}

#[gpui_kit::test]
fn quick_actions_and_hub_details_return_to_the_drawer(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.tap("back");
    for (action, panel) in
        [("quick-settings", "show-performance-stats".into()), ("quick-new", ElementId::Name("repo-repo-1".into()))]
    {
        phone.tap("workspace-search");
        phone.tap(action);
        assert!(phone.has(panel), "{action} did not open its panel");
        phone.tap("back");
        assert!(phone.has("return-to-chat"));
    }
    phone.tap("hubs");
    phone.choose("Hub details");
    assert!(phone.has("forget"));
    phone.tap("back");
    assert!(phone.has("return-to-chat"));
}

#[gpui_kit::test]
fn a_swipe_scrolls_only_the_table_it_started_in(cx: &mut TestAppContext) {
    use protocol::link::Link;
    use test_hub::events::{first_turn, text, user_prompt};

    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let first = Link::Project(hub.project("morning-departures"));
    let second = Link::Project(hub.project("evening-departures"));
    let table = |project: &Link| {
        format!(
            "| Project | First departure | Last departure | Destination |\n\
             | --- | --- | --- | --- |\n\
             | [Trains]({project}) | 08:00 | 11:00 | Central Station |"
        )
    };
    let reply = format!("{}\n\n{}", table(&first), table(&second));
    hub.chat(&workspace.id, SessionStatus::Idle, first_turn(user_prompt("Show the schedules"), [text("a", &reply)]));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    let first = format!("chip/{first}/");
    let second = format!("chip/{second}/");
    phone.wait("both tables", |p| p.found_starting(&first).is_some() && p.found_starting(&second).is_some());
    let first = phone.found_starting(&first).unwrap();
    let second = phone.found_starting(&second).unwrap();
    let before = phone.bounds(first.clone());
    let other = phone.bounds(second.clone());
    let y = f32::from(before.center().y);
    swipe(&mut phone, (315.0, y), (190.0, y));
    let left = phone.bounds(first.clone()).left();
    assert!(left < before.left());
    assert_eq!(phone.bounds(second), other);
    swipe(&mut phone, (80.0, y), (195.0, y));
    assert!(phone.bounds(first).left() > left);
    assert!(!phone.has("return-to-chat"));
}

#[gpui_kit::test]
fn a_wide_file_in_a_reply_keeps_its_sideways_swipe(cx: &mut TestAppContext) {
    use test_hub::events::{first_turn, read_back, read_lines, user_prompt};

    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    let read = read_lines("read", "tool-1", "stations.rs", 1, 1);
    let result = read_back("tool-1", 1, &"terminus ".repeat(35));
    hub.chat(&workspace.id, SessionStatus::Idle, first_turn(user_prompt("Show the route"), [read, result]));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("the file", |p| p.has_control("Read 1 line"));
    phone.tap_labelled("Read 1 line");
    let output = phone.found_starting("file/event/").unwrap();
    let before = phone.bounds(output.clone());
    let y = f32::from(before.center().y);
    // A swipe that's cancelled leaves nothing coasting, as a slow one does. The next touch then starts afresh, on the
    // scrollbar, which covers the middle of a file this short.
    for ends in [TouchPhase::Ended, TouchPhase::Cancelled] {
        swipe_until(&mut phone, (315.0, y), (80.0, y), ends);
        let left = phone.bounds(output.clone()).origin.x;
        assert!(left < before.origin.x);
        swipe(&mut phone, (80.0, y), (195.0, y));
        assert_eq!(phone.bounds(output.clone()).origin.x, left + px(115.0), "after one that {ends:?}");
    }
    assert!(!phone.has("return-to-chat"));
}
