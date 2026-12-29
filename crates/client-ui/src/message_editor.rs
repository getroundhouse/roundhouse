use gpui_kit::base::GlobalState;
use gpui_kit::component::input::{InputEditsEvent, InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, Size, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement as _, MouseButton,
    ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, div,
};
use look::{Space, Type, Typeset as _};

use crate::references::{Links, prompt_links};

#[must_use]
pub struct MessageOptions {
    input: Option<Entity<TextareaState>>,
    rows: std::ops::RangeInclusive<usize>,
    placeholder: &'static str,
    place: dictation_ui::Place,
    dictation_enabled: bool,
    submit_on_enter: bool,
    sentences: bool,
}

impl MessageOptions {
    pub fn new(place: dictation_ui::Place, placeholder: &'static str, rows: std::ops::RangeInclusive<usize>) -> Self {
        Self { input: None, rows, placeholder, place, dictation_enabled: true, submit_on_enter: true, sentences: false }
    }

    /// Keep the existing text, caret, undo history and focus when the owner of a composer changes.
    pub fn continuing(mut self, input: Entity<TextareaState>) -> Self {
        self.input = Some(input);
        self
    }

    pub fn dictation_enabled(mut self, enabled: bool) -> Self {
        self.dictation_enabled = enabled;
        self
    }

    /// Enter inserts a line break. The surrounding view supplies a separate action to send.
    pub fn enter_inserts_newline(mut self) -> Self {
        self.submit_on_enter = false;
        self
    }

    pub fn autocorrect_sentences(mut self) -> Self {
        self.sentences = true;
        self
    }
}

/// Use this for text a person writes to an agent, including prompts, notes, answers and review comments.
/// Keep secret answers in a masked input.
///
/// Draw with [`Self::writing_area`] to get link chips and dictation. The surrounding view decides
/// what Enter does, when dictation is available and how to keep the draft.
pub struct MessageEditor {
    pub input: Entity<TextareaState>,
    pub dictation: Entity<dictation_ui::Field>,
    speech: ScrollHandle,
    max_rows: usize,
    _subscriptions: [Subscription; 4],
}

impl MessageEditor {
    pub fn new<V: 'static>(
        options: MessageOptions,
        about: impl Fn(&V, &str, &App) -> dictation_ui::About + 'static,
        dictated: impl Fn(&mut V, &dictation_ui::Event, &mut Window, &mut Context<V>) + 'static,
        changed: impl Fn(&mut V, &Entity<TextareaState>, &InputEvent, &mut Window, &mut Context<V>) + 'static,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let MessageOptions { input, rows, placeholder, place, dictation_enabled, submit_on_enter, sentences } = options;
        let max_rows = *rows.end();
        let input = if let Some(input) = input {
            input.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
            input
        } else {
            cx.new(|cx| {
                let input = TextareaState::new(window, cx)
                    .auto_grow(*rows.start(), *rows.end())
                    .submit_on_enter(submit_on_enter)
                    .placeholder(placeholder);
                if sentences {
                    input.autocorrect(true).autocapitalize(gpui_kit::Autocapitalize::Sentences)
                } else {
                    input
                }
            })
        };
        let edits = cx.subscribe(&input, |_, input, event: &InputEditsEvent, cx| {
            input.update(cx, |input, cx| prompt_links::edited(input, event, cx));
        });
        let events = cx.subscribe_in(&input, window, move |view, input, event, window, cx| {
            if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
            changed(view, input, event, window, cx);
        });
        let typed = input.clone();
        let about = move |host: &V, cx: &App| about(host, &typed.read(cx).text().to_string(), cx);
        let (dictation, [words, live]) =
            dictation_ui::Field::attach(&input, place, dictation_enabled, about, dictated, window, cx);
        Self { input, dictation, max_rows, speech: ScrollHandle::new(), _subscriptions: [edits, events, words, live] }
    }

    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string()
    }

    /// Replacing the whole draft emits no edit. Restore the links together with the text and caret.
    pub fn restore(&self, text: String, caret: usize, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(prompt_links::draft(text), window, cx);
            input.set_selected_range(caret..caret, cx);
        });
    }

    pub fn restore_at_end(&self, text: String, window: &mut Window, cx: &mut App) {
        let end = text.len();
        self.restore(text, end, window, cx);
    }

    pub fn clear(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// For views that lay out live words and dictation controls themselves. Call [`Links::drawing`]
    /// when drawing the view, including when the field is empty or has gone.
    pub fn textarea(&self, links: &Links<()>, window: &Window, cx: &App) -> Textarea {
        Textarea::new(&self.input)
            .appearance(false)
            .when(!self.input.read(cx).tokens().is_empty(), |field| links.with_chips(field, window, cx))
    }

    /// A field inside a question or a proposal, where only part of the surface accepts text.
    pub fn writing_field(
        &self,
        links: &Links<()>,
        preview: Option<Div>,
        configure: impl FnOnce(Textarea) -> Textarea,
        window: &Window,
        cx: &mut App,
    ) -> Div {
        let size = Size::Medium;
        let words = self.writing_area(links, size, None, configure, window, cx);
        let focused = preview.is_none() && self.focused(window, cx) && !self.dictation.read(cx).is_dictating();
        let words = match preview {
            Some(line) => self.with_speech(words, line, size, window),
            None => words,
        };
        crate::writing::field(focused, cx)
            .px(Space::Medium.size() - size.input_px())
            .py(Space::Medium.size() - size.input_py())
            .child(words)
            .child(self.dictation.read(cx).edge(crate::writing::CORNER))
    }

    /// The same inset for text and live words. Clicking the space below a short message focuses the field
    /// without selecting text elsewhere in the window.
    pub fn writing_area(
        &self,
        links: &Links<()>,
        size: Size,
        inset: Option<look::Space>,
        configure: impl FnOnce(Textarea) -> Textarea,
        window: &Window,
        cx: &mut App,
    ) -> Div {
        links.drawing(cx);
        let input = configure(self.textarea(links, window, cx).with_size(size).typeset(Type::Body, window));
        let focus = self.input.focus_handle(cx);
        let area = v_flex()
            .w_full()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                GlobalState::suppress_text_selection(cx);
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .when_some(inset, |d, pad| d.px(pad).pt(pad))
            .child(input);
        let area = match self.dictation.read(cx).live_line(window, cx) {
            Some(line) => {
                let interim =
                    div().when_some(inset, gpui_kit::Styled::px).pt(Space::XSmall).child(line.px(size.input_px()));
                self.with_speech(area, interim, size, window)
            }
            None => area,
        };
        dictation_ui::Field::keys(area, &self.dictation)
    }

    /// The textarea follows its caret. Until speech is final, follow the last spoken line instead.
    fn with_speech(&self, typed: Div, live: Div, size: Size, window: &Window) -> Div {
        self.speech.scroll_to_bottom();
        let height = Type::Body.default_lines(window) * self.max_rows + size.input_py() * 2.0;
        v_flex().w_full().child(
            v_flex()
                .id("spoken-draft")
                .test_support()
                .max_h(height)
                .track_scroll(&self.speech)
                .overflow_y_scroll()
                .child(typed.flex_none())
                .child(live.flex_none()),
        )
    }
}
