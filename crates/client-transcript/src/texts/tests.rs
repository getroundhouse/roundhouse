use gpui_kit::TestAppContext;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::Seq;

use super::{Among, Draws, Of, Place, TextAt, TextKey, Texts, Written};
use crate::fixtures::{event, log};
use crate::selection::Selection;

fn at(seq: u64) -> TextAt {
    TextAt::only(Seq::new(seq), 0)
}

fn words() -> EventBody {
    let blocks = vec![ContentBlock::text("words")];
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

#[test]
fn the_subagent_tab_s_head_comes_before_every_row_s_texts_and_the_end_of_the_chat_and_its_foot_after() {
    let (head, foot) = (TextAt::first_of(Of::Head), TextAt::first_of(Of::Foot));
    let rows = [TextAt::only(Seq::default(), 0), TextAt::only(Seq::new(u64::MAX), usize::MAX)];
    let end = [TextAt::at_the_end(0), TextAt::at_the_end(usize::MAX)];

    assert!(rows.iter().all(|row| head < *row && end.iter().all(|end| row < end)), "{head:?} {rows:?} {end:?}");
    assert!(end.iter().all(|end| *end < foot), "{end:?} {foot:?}");
}

#[test]
fn a_text_whose_event_is_let_go_of_is_kept_while_any_of_it_is_selected() {
    let texts = Texts::without_redraws();
    for seq in 1..=3 {
        texts.drawn_at(at(seq), "words");
    }
    let held = log([event(Seq::new(3), words())]);

    texts.let_go(&held, Some(&(at(2)..=at(3))));
    let kept = [1, 2, 3].map(|seq| texts.keeps(&TextKey::of(at(seq))));
    texts.let_go(&held, None);

    assert_eq!(kept, [false, true, true], "what's loaded, and what's selected");
    assert!(!texts.keeps(&TextKey::of(at(2))), "until it isn't");
}

#[test]
fn the_subagent_tab_s_head_and_foot_are_kept_whatever_the_log_lets_go_of() {
    let texts = Texts::without_redraws();
    let (head, foot) = (TextAt::first_of(Of::Head), TextAt::first_of(Of::Foot));
    texts.drawn_at(head, "What it was asked");
    texts.drawn_at(foot, "What it reported");

    texts.let_go(&log([]), None);

    assert!(texts.keeps(&TextKey::of(head)) && texts.keeps(&TextKey::of(foot)));
}

fn nests(texts: &Texts, selection: &Selection, block: usize, names: &[&'static str]) {
    texts.new_frame();
    texts.drawing(Of::Event(Seq::new(1)), || {
        for name in names {
            let place = Place::NextNested { seq: Seq::new(1), block };
            texts.draw(
                selection,
                &Written { at: place, ..Written::unfound(at(1), named(name).0, "words") },
                Draws::default(),
            );
        }
    });
}

fn named(name: &'static str) -> TextKey {
    TextKey::named(name)
}

fn nested(block: usize, n: usize) -> TextAt {
    TextAt { of: Of::Event(Seq::new(1)), block, among: Among::Nested(n) }
}

/// Block by block, and from the first again each time the row is drawn.
#[gpui_kit::test]
fn a_nested_text_is_placed_after_those_its_block_has_drawn_so_far(cx: &mut TestAppContext) {
    let texts = Texts::without_redraws();
    let selection = Selection::new(texts.clone(), cx.update(|cx| cx.focus_handle()));

    texts.new_frame();
    texts.drawing(Of::Event(Seq::new(1)), || {
        for (block, name) in [(2, "first"), (2, "second"), (3, "other block's")] {
            let place = Place::NextNested { seq: Seq::new(1), block };
            texts.draw(
                &selection,
                &Written { at: place, ..Written::unfound(at(1), named(name).0, "words") },
                Draws::default(),
            );
        }
    });
    let once = ["first", "second", "other block's"].map(|name| texts.place_of(&named(name)));
    nests(&texts, &selection, 2, &["first", "second"]);
    let again = ["first", "second"].map(|name| texts.place_of(&named(name)));

    assert_eq!(once, [nested(2, 0), nested(2, 1), nested(3, 0)].map(Some), "each block counts its own texts");
    assert_eq!(again, [nested(2, 0), nested(2, 1)].map(Some), "and from the first again each time the row is drawn");
}

/// It has no place, rather than staying hidden at a place after one that came after it, where a selection ending in it
/// would take in the other.
#[gpui_kit::test]
fn a_nested_text_that_is_no_longer_drawn_has_no_place(cx: &mut TestAppContext) {
    let texts = Texts::without_redraws();
    let selection = Selection::new(texts.clone(), cx.update(|cx| cx.focus_handle()));
    nests(&texts, &selection, 0, &["a thought", "another", "words"]);

    nests(&texts, &selection, 0, &["words"]);
    let closed = ["a thought", "another", "words"].map(|name| texts.place_of(&named(name)));
    texts.let_go(&log([event(Seq::new(1), words())]), None);
    let kept = texts.keeps(&named("another"));
    nests(&texts, &selection, 0, &["a thought", "another", "words"]);
    let opened = ["a thought", "another", "words"].map(|name| texts.place_of(&named(name)));

    assert_eq!(closed, [None, None, Some(nested(0, 0))]);
    assert!(kept, "kept while its row is loaded, to draw at once when it's shown again");
    assert_eq!(opened, [nested(0, 0), nested(0, 1), nested(0, 2)].map(Some));
}

#[test]
fn a_moved_prompt_keeps_its_text_without_the_event_that_settled_it() {
    use client_core::transcript_log::TranscriptLog;
    use protocol::client::reader::{Body, Delivery, Document};
    use protocol::prompt::{Prompt, PromptFrom};

    let document = Document { chat: "chat".into(), child: None };
    let body = Body::UserPrompt { client_msg_id: None, prompt: Prompt::new("Continue"), from: PromptFrom::Person };
    let mut prompt = protocol::fixtures::item(Seq::FIRST, body);
    prompt.delivery = Delivery::Taken(Seq::new(12));
    prompt.order.position = protocol::model::Place::new(9);
    let held = TranscriptLog::from_items(&document, vec![prompt]);
    let texts = Texts::without_redraws();
    texts.drawn_at(at(12), "Continue");

    texts.let_go(&held, None);

    assert!(texts.keeps(&TextKey::of(at(12))));
}
