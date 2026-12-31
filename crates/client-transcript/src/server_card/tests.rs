use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, Entity, Modifiers, TestAppContext, VisualTestContext};
use protocol::capability::asking::{Choose, Field, FieldKind, Required, ServerAnswer, TextFormat};
use serde_json::{Value, json};

use super::ServerCard;
use super::examples::{delivery, field, format, option, request, text};

struct Form<'a> {
    view: Entity<ServerCard>,
    sent: Rc<RefCell<Vec<ServerAnswer>>>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Form<'a> {
    fn open(fields: Vec<Field>, cx: &'a mut TestAppContext) -> Self {
        let request = request("Mail", "**Check the draft**", fields);
        cx.update(|cx| {
            gpui_kit::init(cx);
            look::apply(look::Combination::COMPUTER, cx);
        });
        let drawn = Rc::default();
        let (view, cx) = cx.add_window_view(|window, cx| {
            look::Combination::give_the_apps_to(window, cx);
            ServerCard::new(request.into(), Rc::clone(&drawn), crate::transcript::ServerMark::named("Mail"), window, cx)
        });
        let sent = Rc::new(RefCell::new(Vec::new()));
        let received = sent.clone();
        cx.update(|window, cx| {
            cx.subscribe(&view, move |_, event: &ServerAnswer, _| received.borrow_mut().push(event.clone())).detach();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        assert!(drawn.get().is_some());
        Self { view, sent, cx }
    }

    fn press(&mut self, id: impl Into<ElementId>) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
    }

    fn choose(&mut self, label: &str) {
        let center = self.cx.update(|window, _| window.find_by_label(label).bounds().center());
        self.cx.simulate_click(center, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn retry(&mut self) {
        self.view.update(self.cx, |card, cx| card.set_sending(false, cx));
        self.cx.run_until_parked();
    }

    fn draft(&mut self, text: &str) {
        self.cx.update(|window, cx| {
            self.view.update(cx, |card, cx| {
                let super::fields::Entry::Lines { editor, .. } = &card.entries[0] else {
                    panic!("expected multiline text")
                };
                editor.input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
            });
        });
        self.cx.run_until_parked();
    }
}

fn accepted(values: Value) -> ServerAnswer {
    ServerAnswer::Accept { values: serde_json::from_value(values).unwrap() }
}

#[gpui_kit::test]
fn a_required_choice_sends_the_selected_wire_value_immediately(cx: &mut TestAppContext) {
    let mut form = Form::open(vec![delivery()], cx);
    form.press("answer");
    form.press("answer");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"delivery":"send"}))]);
    form.retry();
    form.press("choices");
    assert_eq!(form.sent.borrow().len(), 1);
    form.choose("Keep the draft");
    assert_eq!(form.sent.borrow()[1], accepted(json!({"delivery":"save"})));
    form.retry();
    form.press("decline");
    form.retry();
    form.press("cancel");
    assert_eq!(form.sent.borrow()[2..], [ServerAnswer::Decline, ServerAnswer::Cancel]);
}

#[gpui_kit::test]
fn choose_offers_even_the_first_answer_when_it_cannot_fit(cx: &mut TestAppContext) {
    let mut field = delivery();
    let FieldKind::Choice { options, .. } = &mut field.kind else { panic!() };
    options[0].label = "Only people already working on this project ".repeat(10);
    let mut form = Form::open(vec![field], cx);
    form.press("choose");
    assert!(form.sent.borrow().is_empty());
    form.press(("server-answer", 0usize));
    assert_eq!(*form.sent.borrow(), [accepted(json!({"delivery":"send"}))]);
}

#[gpui_kit::test]
fn the_menu_waits_for_an_explicit_selection(cx: &mut TestAppContext) {
    let mut form = Form::open(vec![delivery()], cx);
    form.press("choices");
    form.cx.update(|window, cx| window.press("escape", cx));
    form.cx.run_until_parked();
    assert!(form.sent.borrow().is_empty());
    form.cx.update(|window, _| assert!(window.try_find(("server-answer", 1usize)).is_none()));
    form.press("choices");
    form.cx.update(|window, cx| window.press("down", cx));
    form.cx.update(|window, cx| window.press("enter", cx));
    form.cx.run_until_parked();
    assert_eq!(*form.sent.borrow(), [accepted(json!({"delivery":"save"}))]);
}

#[gpui_kit::test]
fn navigating_a_long_menu_scrolls_the_last_answer_into_view(cx: &mut TestAppContext) {
    let mut field = delivery();
    let FieldKind::Choice { options, .. } = &mut field.kind else { panic!() };
    for i in 2..60 {
        options.push(option(&format!("team-{i}"), &format!("Share with team {i}"), false));
    }
    let mut form = Form::open(vec![field], cx);
    form.press("choices");
    form.cx.update(|window, cx| window.press("up", cx));
    form.cx.run_until_parked();
    form.choose("Share with team 59");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"delivery":"team-59"}))]);
}

#[gpui_kit::test]
fn an_optional_choice_can_still_be_cleared_and_submitted(cx: &mut TestAppContext) {
    let mut form = Form::open(vec![Field { required: Required::No, ..delivery() }], cx);
    form.choose("Keep the draft");
    form.choose("Keep the draft");
    assert!(form.sent.borrow().is_empty());
    form.press("submit");
    assert_eq!(*form.sent.borrow(), [accepted(json!({}))]);
}

#[gpui_kit::test]
fn correcting_the_last_field_preserves_defaults_and_only_submit_shares_them(cx: &mut TestAppContext) {
    let fields = vec![
        field(
            "count",
            "Count",
            FieldKind::Number { integer: true, default: Some(4.into()), minimum: Some(1.into()), maximum: None },
        ),
        field("email", "Email", text(None, Some(TextFormat::Email))),
        Field { required: Required::No, ..field("notes", "Notes", text(None, None)) },
        field("copy", "Copy", FieldKind::YesOrNo { default: None }),
    ];
    let mut form = Form::open(fields, cx);
    form.cx.update(|window, _| assert_eq!(window.find("submit").disabled(), Some(true)));
    form.press("submit");
    form.press(("field", 1usize));
    form.cx.update(|window, cx| window.input("maya@", cx));
    form.press("submit");
    assert!(form.sent.borrow().is_empty());

    form.cx.update(|window, cx| window.input("example.com", cx));
    form.press("submit");
    form.cx.update(|window, _| {
        for id in ["submit", "decline", "cancel"] {
            assert_eq!(window.find(id).disabled(), Some(true));
        }
    });
    form.press("cancel");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"count":4, "email":"maya@example.com", "copy":false}))]);

    form.retry();
    form.press(("check", 3usize));
    form.press("submit");
    form.retry();
    form.press("decline");
    form.retry();
    form.press("cancel");
    assert_eq!(
        form.sent.borrow()[1..],
        [
            accepted(json!({"count":4, "email":"maya@example.com", "copy":true})),
            ServerAnswer::Decline,
            ServerAnswer::Cancel
        ]
    );
}

#[gpui_kit::test]
fn choices_send_the_servers_values_in_display_order_and_respect_the_limit(cx: &mut TestAppContext) {
    let fields = vec![
        format(true),
        field(
            "items",
            "Items",
            FieldKind::Choice {
                options: vec![option("a", "First", false), option("b", "Second", true), option("c", "Third", false)],
                choose: Choose::Several,
                min_items: Some(1),
                max_items: Some(2),
            },
        ),
    ];
    let mut form = Form::open(fields, cx);
    form.choose("Spreadsheet");
    form.choose("Third");
    form.choose("First");
    form.press("submit");
    assert!(form.sent.borrow().is_empty());

    form.choose("Second");
    form.press("submit");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"format":"csv", "items":["a","c"]}))]);
}

#[gpui_kit::test]
fn a_request_without_fields_sends_an_empty_form_on_confirmation(cx: &mut TestAppContext) {
    let mut form = Form::open(vec![], cx);
    form.choose("Confirm");
    assert_eq!(*form.sent.borrow(), [accepted(json!({}))]);
}

#[gpui_kit::test]
fn reviewing_a_default_keeps_its_tabs_and_line_breaks(cx: &mut TestAppContext) {
    let draft = "To the team,\n\tSee you on Friday.";
    let mut form = Form::open(vec![field("draft", "Draft", text(Some(draft), None))], cx);
    form.press("submit");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"draft": draft}))]);
}

#[gpui_kit::test]
fn optional_booleans_distinguish_skipping_from_no_and_can_be_cleared(cx: &mut TestAppContext) {
    let copy = Field { required: Required::No, ..field("copy", "Copy", FieldKind::YesOrNo { default: None }) };
    let mut form = Form::open(vec![copy], cx);
    form.press("submit");
    for label in ["No", "Yes", "Yes"] {
        form.retry();
        form.choose(label);
        form.press("submit");
    }
    assert_eq!(
        *form.sent.borrow(),
        [accepted(json!({})), accepted(json!({"copy":false})), accepted(json!({"copy":true})), accepted(json!({}))]
    );
}

#[gpui_kit::test]
fn blank_text_accepts_the_same_lines_as_a_prefilled_field(cx: &mut TestAppContext) {
    let mut form = Form::open(vec![field("draft", "Draft", text(Some(""), None))], cx);
    form.cx.update(|window, _| assert_eq!(window.find("submit").disabled(), Some(true)));
    let draft = "First line\nSecond line";
    form.draft(draft);
    form.press("submit");
    assert_eq!(*form.sent.borrow(), [accepted(json!({"draft":draft}))]);
}

#[gpui_kit::test]
fn an_oversized_answer_can_be_shortened_before_submitting(cx: &mut TestAppContext) {
    let mut choice = delivery();
    let FieldKind::Choice { options, .. } = &mut choice.kind else { panic!() };
    options[0].value = "a".repeat(511 * 1024);
    let mut form = Form::open(vec![field("draft", "Draft", text(None, None)), choice], cx);
    form.choose("Send now");
    form.draft(&"b".repeat(1024));
    form.cx.update(|window, _| assert_eq!(window.find("submit").disabled(), Some(true)));
    form.press("submit");
    assert!(form.sent.borrow().is_empty());

    form.draft("short");
    form.press("submit");
    assert_eq!(form.sent.borrow().len(), 1);
}

#[gpui_kit::test]
fn a_link_in_a_server_message_cannot_launch_an_application(cx: &mut TestAppContext) {
    use gpui_kit::{Context, IntoElement, Render, Window, point, px};

    use crate::selection::Selection;
    use crate::texts::{Draws, TextAt, Texts, Written};

    struct Link {
        server: bool,
    }

    impl Render for Link {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let source = "[Read the draft](example://open)";
            if self.server {
                return super::markdown(source, cx);
            }
            let texts = Texts::without_redraws();
            let selection = Selection::new(texts.clone(), cx.focus_handle());
            let at = TextAt::on_page(0);
            let written = Written::unfound(at, "link".into(), source);
            texts.drawing(at.of, || texts.draw(&selection, &written, Draws::Standard))
        }
    }

    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(look::Combination::COMPUTER, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        Link { server: true }
    });
    let first_word = point(px(10.0), px(10.0));
    cx.run_until_parked();
    cx.simulate_click(first_word, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);

    // Check the same click reaches an ordinary Markdown link.
    view.update(cx, |view, cx| {
        view.server = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_click(first_word, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("example://open"));
}
