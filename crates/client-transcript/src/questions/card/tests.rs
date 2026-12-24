use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, Entity, TestAppContext, VisualTestContext};
use protocol::capability::asking::{QuestionAnswer, TypedAnswer};
use protocol::model::ChatQuestion;

use super::{QuestionCard, QuestionEdit, QuestionPages};

fn item(options: &[&str], several: bool) -> ChatQuestion {
    let question = protocol::fixtures::question("Which projects?", options, several);
    ChatQuestion { question, context: None }
}

fn open<'a>(
    items: Vec<ChatQuestion>,
    draft: &[QuestionAnswer],
    cx: &'a mut TestAppContext,
) -> (Entity<QuestionCard>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(look::Combination::COMPUTER, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        QuestionCard::new(QuestionPages::new(items, draft).unwrap(), 0, window, cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn press(id: impl Into<ElementId>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.click(id, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_note_stays_with_the_question_when_the_choice_changes(cx: &mut TestAppContext) {
    let (card, cx) = open(vec![item(&["App", "Site"], false)], &[], cx);
    press(("choice", 1usize), cx);
    press("write", cx);
    cx.update(|window, cx| window.input("After tests.", cx));
    cx.run_until_parked();
    press(("choice", 0usize), cx);
    let (_, answers) = card.read_with(cx, QuestionCard::draft);
    assert_eq!(answers, [QuestionAnswer { picked: vec![0], typed: Some("After tests.".to_owned()) }]);
    press(("choice", 0usize), cx);
    let (_, answers) = card.read_with(cx, QuestionCard::draft);
    assert_eq!(answers, [QuestionAnswer { picked: vec![], typed: Some("After tests.".to_owned()) }]);
}

#[gpui_kit::test]
fn a_single_choice_moves_to_the_next_blank_but_never_sends(cx: &mut TestAppContext) {
    let one = item(&["App", "Site"], false);
    let words = QuestionAnswer { typed: Some("After tests.".to_owned()), ..Default::default() };
    let items = vec![one.clone(), item(&[], false), one];
    let (card, cx) = open(items, &[QuestionAnswer::default(), words.clone()], cx);

    press(("choice", 0usize), cx);
    assert_eq!(card.read_with(cx, QuestionCard::draft).0, 2);
    press("back", cx);
    press("back", cx);
    press(("choice", 0usize), cx);
    assert_eq!(card.read_with(cx, QuestionCard::draft).0, 0, "clearing a choice stays put");

    press("next", cx);
    press("next", cx);
    press(("choice", 1usize), cx);
    assert_eq!(card.read_with(cx, QuestionCard::draft).0, 0, "the only blank is earlier");
    press(("choice", 0usize), cx);
    let (index, draft) = card.read_with(cx, QuestionCard::draft);
    assert_eq!(index, 0);
    assert_eq!(draft[0].picked, [0]);
    assert_eq!(draft[1], words);
    assert_eq!(draft[2].picked, [1]);
    assert!(!card.read_with(cx, |card, _| card.sending));
}

#[gpui_kit::test]
fn the_arrow_keys_move_the_cursor_inside_an_answer(cx: &mut TestAppContext) {
    let items = vec![item(&[], false), item(&[], false), item(&[], false)];
    let (card, cx) = open(items, &[], cx);
    press("next", cx);
    press("input-state", cx);
    cx.update(|window, cx| {
        window.input("Site.", cx);
        window.press("left", cx);
        window.input(" first", cx);
        window.press("right", cx);
        window.input(" Then app.", cx);
    });
    cx.run_until_parked();

    let (index, draft) = card.read_with(cx, QuestionCard::draft);
    assert_eq!(index, 1);
    assert_eq!(draft[1].typed.as_deref(), Some("Site first. Then app."));
}

#[gpui_kit::test]
fn changing_pages_keeps_each_draft_and_send_skips_blank_pages(cx: &mut TestAppContext) {
    let items = vec![item(&["App", "Site"], true), item(&[], false), item(&[], false), item(&[], false)];
    let blank = QuestionAnswer { typed: Some("   ".to_owned()), ..Default::default() };
    let words = QuestionAnswer { typed: Some("After tests.".to_owned()), ..Default::default() };
    let draft = [QuestionAnswer::default(), blank.clone(), words.clone()];
    let (card, cx) = open(items, &draft, cx);
    let edits = Rc::new(Cell::new(0));
    let changed = edits.clone();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let received = sent.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&card, move |_, event, _| match event {
            QuestionEdit::Changed => changed.set(changed.get() + 1),
            QuestionEdit::Submit(answers) => received.borrow_mut().push(answers.clone()),
            QuestionEdit::Error(e) => panic!("{e}"),
        })
    });
    press(("choice", 1usize), cx);
    press(("choice", 0usize), cx);
    assert_eq!(edits.get(), 2);
    press("next", cx);
    press("next", cx);
    press("back", cx);
    assert_eq!(edits.get(), 2, "paging through a group must not save a draft");
    let (index, draft) = card.read_with(cx, QuestionCard::draft);
    assert_eq!(index, 1);
    assert_eq!(draft[1], blank);
    assert_eq!(draft[2], words);
    assert!(sent.borrow().is_empty());
    press("answer", cx);
    let both = QuestionAnswer { picked: vec![0, 1], typed: None };
    assert_eq!(*sent.borrow(), [vec![both, QuestionAnswer::default(), words, QuestionAnswer::default()]]);
}

#[gpui_kit::test]
fn a_fixed_choice_has_no_field_and_skip_does_not_send_the_draft(cx: &mut TestAppContext) {
    let mut fixed = item(&["App", "Site"], false);
    fixed.question.typed = TypedAnswer::No;
    fixed.question.options[0].recommended = true;
    let (card, cx) = open(vec![fixed], &[], cx);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let received = sent.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&card, move |_, event, _| {
            if let QuestionEdit::Submit(answers) = event {
                received.borrow_mut().push(answers.clone());
            }
        })
    });
    assert!(cx.update(|window, _| window.find_all("write").is_empty()));
    cx.update(|window, _| {
        let suggestion = window.find(("choice", 0usize));
        assert_eq!(suggestion.label(), Some("App, recommended"));
        assert_eq!(suggestion.selected(), Some(false));
        assert_eq!(window.find(("choice", 1usize)).label(), Some("Site"));
    });
    press("answer", cx);
    assert!(sent.borrow().is_empty());
    press(("choice", 1usize), cx);
    press("skip", cx);
    assert_eq!(*sent.borrow(), [vec![QuestionAnswer::default()]]);
    press(("choice", 0usize), cx);
    press("answer", cx);
    assert_eq!(sent.borrow().len(), 1);
    assert_eq!(card.read_with(cx, QuestionCard::draft).1[0].picked, [1]);
    card.update(cx, |card, cx| card.set_sending(false, cx));
    cx.run_until_parked();
    press(("choice", 0usize), cx);
    assert_eq!(card.read_with(cx, QuestionCard::draft).1[0].picked, [0]);
}

struct Speaking(Entity<QuestionCard>);

impl gpui_kit::Render for Speaking {
    fn render(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, div, px};
        use look::Typeset as _;
        let live = div()
            .id("interim")
            .test_support()
            .flex_none()
            .typeset(look::Type::Body, window)
            .child("When the sidebar gets narrow, shorten the branch name before hiding the badge. ".repeat(5));
        let controls = div().id("finish").test_support().h(px(32.0));
        let card = self
            .0
            .update(cx, |card, cx| card.draw(Some((div().flex_none().child(live), div().child(controls))), window, cx));
        div().w(px(380.0)).child(card)
    }
}

#[gpui_kit::test]
fn the_last_spoken_line_scrolls_into_view_above_the_controls(cx: &mut TestAppContext) {
    use gpui_kit::AppContext as _;
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(look::Combination::COMPUTER, cx);
    });
    let draft = QuestionAnswer { typed: Some("An earlier sentence.\n".repeat(8)), ..Default::default() };
    let pages = QuestionPages::new(vec![item(&[], false)], &[draft]).unwrap();
    let (_, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        Speaking(cx.new(|cx| QuestionCard::new(pages, 0, window, cx)))
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let field = window.find("spoken-draft").bounds();
        let words = window.find("interim").bounds();
        let controls = window.find("finish").bounds();
        assert!(words.size.height > field.size.height, "the live answer must exceed the field");
        assert!(words.top() < field.top(), "long speech must scroll");
        assert!(words.bottom() <= field.bottom(), "{words:?} outside {field:?}");
        assert!(field.bottom() <= controls.top());
    });
}
