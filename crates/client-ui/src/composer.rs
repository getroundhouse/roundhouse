//! A prompt keeps its files above its words and its actions in reach as the text grows.
//! The caller supplies the available controls and decides what submitting the prompt does.

use gpui_kit::component::attachment::AttachmentGroup;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{Corner, Space, Type, Typeset as _};

/// New prompts have room for four lines in chat and seven in the workspace dialog, including live words.
#[derive(Clone, Copy)]
pub enum PromptLayout {
    Chat,
    NewWorkspace,
}

impl PromptLayout {
    pub const CORNER: Corner = Corner::Card;
}

#[must_use]
pub struct Composer<'a> {
    words: Div,
    actions: AnyElement,
    files: Option<AttachmentGroup>,
    recording: Option<&'a dictation_ui::Field>,
}

impl<'a> Composer<'a> {
    pub fn new(words: Div, actions: impl IntoElement) -> Self {
        Self { words, actions: actions.into_any_element(), files: None, recording: None }
    }

    pub fn attachments(mut self, files: Option<AttachmentGroup>) -> Self {
        self.files = files;
        self
    }

    pub fn recording(mut self, field: &'a dictation_ui::Field) -> Self {
        self.recording = Some(field);
        self
    }

    pub fn new_prompt<E: ParentElement>(
        self,
        root: E,
        layout: PromptLayout,
        warning: Option<impl Into<gpui_kit::SharedString>>,
        window: &Window,
        cx: &App,
    ) -> E {
        let dialog = matches!(layout, PromptLayout::NewWorkspace);
        let pad = if dialog { Space::Small } else { Space::Medium };
        let warning = warning.map(|text| {
            let text = text.into();
            div()
                .id("composer-warning")
                .test_support()
                .aria_label(text.clone())
                .px(pad)
                .when(!dialog, |v| v.pt(pad))
                .typeset(Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(text)
        });
        // Keep the queue hint clear of the level track that opens above the chat toolbar.
        self.place(root, PromptLayout::CORNER, pad.size(), |root, words| match layout {
            PromptLayout::Chat => root.children(warning).child(words.min_h(px(104.0))),
            PromptLayout::NewWorkspace => {
                root.child(words.id("new-workspace-writing").test_support().min_h(px(164.0))).children(warning)
            }
        })
    }

    pub fn compact(mut self, focused: bool, cx: &App) -> Div {
        let frame = crate::writing::frame(focused, cx).bg(look::colors(cx).inset).p(Space::Small);
        self.actions = div().pt(Space::Medium).child(self.actions).into_any_element();
        self.place(frame, crate::writing::CORNER, px(0.0), ParentElement::child)
    }

    fn place<E: ParentElement>(
        self,
        root: E,
        corner: Corner,
        pad: gpui_kit::Pixels,
        write: impl FnOnce(E, Div) -> E,
    ) -> E {
        let files = self.files.map(|row| row.px(pad).pt(pad));
        write(root.children(files), self.words)
            .child(self.actions)
            .children(self.recording.map(|field| field.edge(corner)))
    }
}
