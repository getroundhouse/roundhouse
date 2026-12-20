use client_ui::MessageEditor;
use client_ui::references::Links;
use gpui_kit::{App, Context, EventEmitter, FocusHandle, ScrollHandle, Window};
use look::Reach;
use protocol::capability::asking::{QuestionAnswer, TypedAnswer};
use protocol::model::{ChatQuestion, QuestionProblem};

use super::super::choice::next_unanswered;

pub struct QuestionCard {
    pub(super) focus: FocusHandle,
    pub(super) pages: Vec<Page>,
    pub(super) showing: usize,
    pub(super) sending: bool,
    pub(super) links: Links<()>,
    pub(super) transcript: Option<gpui_kit::WeakEntity<crate::Transcript>>,
    pub(super) drawn: Option<std::rc::Rc<std::cell::Cell<Option<client_ui::CardVisibility>>>>,
}

pub enum QuestionEdit {
    Changed,
    Submit(Vec<QuestionAnswer>),
    Error(String),
}

impl EventEmitter<QuestionEdit> for QuestionCard {}

pub(super) struct Page {
    pub(super) item: ChatQuestion,
    pub(super) picked: Vec<u32>,
    pub(super) saved: Option<String>,
    pub(super) writing: Option<MessageEditor>,
    pub(super) scroll: ScrollHandle,
}

impl Page {
    pub(super) fn placeholder(&self) -> &'static str {
        if self.picked.is_empty() { "Write an answer…" } else { "Add a note…" }
    }

    pub(super) fn can_write(&self) -> bool {
        self.item.question.typed == TypedAnswer::Yes
    }

    /// Counting a long group while typing only needs to know if each field has any words.
    pub(super) fn answered(&self, cx: &App) -> bool {
        !self.picked.is_empty()
            || match &self.writing {
                Some(editor) => editor.input.read(cx).text().chars().any(|c| !c.is_whitespace()),
                None => self.saved.as_ref().is_some_and(|text| !text.trim().is_empty()),
            }
    }

    fn answer(&self, cx: &App) -> QuestionAnswer {
        let typed = self.writing.as_ref().map(|editor| editor.text(cx)).or_else(|| self.saved.clone());
        QuestionAnswer { picked: self.picked.clone(), typed }
    }
}

/// A group checked before any input is created. Open fields only need an editor when their page is shown.
pub struct QuestionPages(Vec<Page>);

impl QuestionPages {
    pub fn new(questions: Vec<ChatQuestion>, drafts: &[QuestionAnswer]) -> Result<Self, QuestionProblem> {
        ChatQuestion::check_draft(&questions, drafts)?;
        let mut pages = Vec::with_capacity(questions.len());
        for (index, item) in questions.into_iter().enumerate() {
            let mut draft = drafts.get(index).cloned().unwrap_or_default();
            draft.picked.sort_unstable();
            pages.push(Page {
                item,
                picked: draft.picked,
                saved: draft.typed,
                writing: None,
                scroll: ScrollHandle::new(),
            });
        }
        Ok(Self(pages))
    }
}

impl QuestionCard {
    pub fn new(pages: QuestionPages, showing: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let showing = showing.min(pages.0.len() - 1);
        let mut card = Self {
            focus: cx.focus_handle(),
            pages: pages.0,
            showing,
            sending: false,
            links: Links::for_editor(cx),
            transcript: None,
            drawn: None,
        };
        card.ensure_field(window, cx);
        card
    }

    pub(crate) fn in_chat(
        &mut self,
        transcript: gpui_kit::WeakEntity<crate::Transcript>,
        drawn: std::rc::Rc<std::cell::Cell<Option<client_ui::CardVisibility>>>,
    ) {
        self.transcript = Some(transcript);
        self.drawn = Some(drawn);
    }

    /// Keep the exact text, even spaces. An empty string also remembers an open field on a single question.
    pub fn draft(&self, cx: &App) -> (usize, Vec<QuestionAnswer>) {
        (self.showing, self.pages.iter().map(|page| page.answer(cx)).collect())
    }

    pub(crate) fn has_answer(&self, cx: &App) -> bool {
        self.pages.iter().any(|page| page.answered(cx))
    }

    fn answers(&self, cx: &App) -> Vec<QuestionAnswer> {
        self.pages
            .iter()
            .map(|page| {
                let mut answer = page.answer(cx);
                answer.typed = answer.typed.filter(|text| !text.trim().is_empty());
                answer
            })
            .collect()
    }

    pub(super) fn pick(&mut self, index: u32, window: &mut Window, cx: &mut Context<Self>) {
        let page = &mut self.pages[self.showing];
        if index as usize >= page.item.question.options.len() {
            return;
        }
        // A note always belongs to the question, even when there can be only one choice.
        match page.picked.binary_search(&index) {
            Ok(at) => {
                page.picked.remove(at);
            }
            Err(at) if page.item.question.several() => page.picked.insert(at, index),
            Err(_) => page.picked = vec![index],
        }
        if let Some(editor) = &page.writing {
            editor.input.update(cx, |input, cx| input.set_placeholder(page.placeholder(), window, cx));
        }
        if !page.item.question.several()
            && !page.picked.is_empty()
            && let Some(next) = next_unanswered(&self.pages, self.showing, |page| page.answered(cx))
        {
            self.show(next, window, cx);
        }
        Self::changed(cx);
    }

    pub(super) fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.showing.checked_add_signed(by).filter(|&i| i < self.pages.len()) {
            self.show(next, window, cx);
            cx.notify();
        }
    }

    pub(super) fn dictating(&self, cx: &App) -> bool {
        self.pages[self.showing].writing.as_ref().is_some_and(|editor| editor.dictation.read(cx).is_dictating())
    }

    fn show(&mut self, next: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending || self.dictating(cx) {
            return;
        }
        if let Some(editor) = &self.pages[self.showing].writing {
            editor.dictation.update(cx, |field, cx| field.set_enabled(false, cx));
        }
        self.showing = next;
        self.ensure_field(window, cx);
        if Reach::of(window) == Reach::Desk {
            window.focus(&self.focus, cx);
        }
    }

    pub(super) fn changed(cx: &mut Context<Self>) {
        cx.emit(QuestionEdit::Changed);
        cx.notify();
    }

    pub(crate) fn set_sending(&mut self, sending: bool, cx: &mut Context<Self>) {
        self.sending = sending;
        if let Some(editor) = &self.pages[self.showing].writing {
            editor.dictation.update(cx, |field, cx| field.set_enabled(!sending, cx));
        }
        cx.notify();
    }

    pub(super) fn submit(&mut self, skip: bool, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let answers = if skip {
            vec![QuestionAnswer::default(); self.pages.len()]
        } else {
            let answers = self.answers(cx);
            if answers.iter().all(QuestionAnswer::is_empty) {
                return;
            }
            answers
        };
        self.set_sending(true, cx);
        cx.emit(QuestionEdit::Submit(answers));
    }
}
