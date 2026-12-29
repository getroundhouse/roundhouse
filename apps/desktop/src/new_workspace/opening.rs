use client_ui::workspace_start::{Flight, Lift, StartPane, progress};
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Bounds, Context, Div, Entity, ParentElement as _, Pixels, SharedString, Styled as _, TextRun, Window, div,
    font, point, px, size,
};
use look::{Lined as _, Signal, Space, Type, Typeset as _};

use super::{NewWorkspacePane, Request};
use crate::attached::Attachments;

/// The first message is only a preview. Nothing here is appended to the transcript.
pub(super) struct Opening {
    lift: Lift,
    from: Bounds<Pixels>,
    words: SharedString,
    files: Vec<client_ui::attached::SentPreview>,
}

pub(crate) struct FollowUp {
    pub(crate) input: Entity<TextareaState>,
    pub(crate) files: Attachments,
}

impl NewWorkspacePane {
    pub(super) fn begin(
        &mut self,
        request: &Request,
        mut files: Vec<client_ui::attached::SentPreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = Bounds::new(self.bounds.origin - self.pane.origin, self.bounds.size);
        for file in &request.coming_back {
            files.push(client_ui::attached::SentPreview::file(file.clone()));
        }
        self.opening = Some(Opening { lift: Lift::begin(cx), from, words: request.prompt.text.clone().into(), files });
        if let Some(next) = self.after_retry.take() {
            self.prompt.restore_at_end(next.text, window, cx);
            self.attached = next.files;
        }
        self.failure = None;
        cx.notify();
    }

    /// Keep the next draft out of the first prompt even if the person retries several times.
    pub(crate) fn refused(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<crate::workspace_pane::Composed> {
        self.opening = None;
        let text = self.prompt.text(cx);
        if text.is_empty() && !self.attached.has_items() {
            return None;
        }
        self.prompt.clear(window, cx);
        Some(crate::workspace_pane::Composed { text, files: std::mem::take(&mut self.attached) })
    }

    pub(crate) fn retrying(&mut self, message: Option<String>, next: Option<crate::workspace_pane::Composed>) {
        self.failure = message;
        self.after_retry = next;
    }

    pub(crate) fn taking_input(&self, cx: &App) -> bool {
        self.reading > 0 || self.prompt.dictation.read(cx).is_dictating()
    }

    pub(crate) fn lifting(&self, window: &mut Window, cx: &App) -> bool {
        self.opening.as_ref().is_some_and(|opening| opening.lift.frame(window, cx).moving())
    }

    pub(crate) fn follow_up(&mut self, cx: &mut Context<Self>) -> FollowUp {
        self.closed(cx);
        FollowUp { input: self.prompt.input.clone(), files: std::mem::take(&mut self.attached) }
    }
}

impl Opening {
    pub(super) fn draw(&self, page: StartPane, width: Pixels, window: &mut Window, cx: &App) -> StartPane {
        let flight = self.lift.frame(window, cx);
        let bar = look::BarSize::Regular.height(window);
        let strip = || h_flex().w_full().flex_none().h(bar).px(Space::Large).line_under(cx);
        let title = self.words.lines().find(|line| !line.trim().is_empty()).unwrap_or("New chat");
        let tab = look::tab("first-chat", title.chars().take(80).collect::<String>(), look::TabWidth::Even)
            .mark(look::chat_mark(Signal::SettingUp, look::Size::Inline, cx))
            .showing(true);
        let chrome = v_flex()
            .flex_none()
            .w_full()
            .opacity(flight.chrome())
            .child(strip().child("New workspace"))
            .child(strip().child(tab));
        let column = (width - Space::Large.size() * 2.0).clamp(px(1.0), px(848.0));
        let mut body = v_flex().w(column).pt(Space::Medium).gap(Space::Large);
        if !self.files.is_empty() {
            let images = self.files.iter().any(client_ui::attached::SentPreview::image);
            let mut group = v_flex().w_full().gap(Space::Small);
            for pictures in [true, false] {
                let mut files = self.files.iter().filter(|f| f.image() == pictures).peekable();
                if files.peek().is_some() {
                    let row = h_flex().w_full().justify_end().flex_wrap().gap(Space::Small);
                    group = group.child(row.children(files.map(|f| f.draw(flight, images, window, cx))));
                }
            }
            body = body.child(group);
        }
        if !self.words.is_empty() {
            body = body.child(self.bubble(flight, width, column, window, cx));
        }
        let label = progress("Creating workspace…", window, cx).opacity(flight.progress());
        let body = v_flex().min_h_0().max_h_full().overflow_hidden().justify_end().child(body.flex_none().child(label));
        let chat = v_flex().size_full().items_center().child(chrome).child(body);
        page.starting(flight, self.from.origin.y, chat)
    }

    fn bubble(&self, flight: Flight, width: Pixels, column: Pixels, window: &Window, cx: &App) -> Div {
        let pad = Space::Large.size();
        let available = (column - pad * 2.0).max(px(1.0));
        let words = &self.words;
        // Moving text through a different wrap would change the shape of the prompt mid-flight.
        let lines = words.split('\n').take(13).fold(0_u16, |n, _| n + 1);
        let fits = lines <= 12 && words.len() <= 4096 && self.files.is_empty();
        let length = if fits {
            words
                .split('\n')
                .map(|line| {
                    let run = TextRun { len: line.len(), font: font(Type::Body.family(cx)), ..TextRun::default() };
                    window.text_system().layout_line(line, Type::Body.size(window), &[run], None).width
                })
                .fold(px(0.0), Pixels::max)
        } else {
            available
        };
        let same = fits && length <= available.min(self.from.size.width - pad * 2.0);
        let extent = size(length, Type::Body.default_lines(window) * f32::from(lines));
        let from = Bounds::new(self.from.origin + point(pad, pad), extent);
        let top = (look::BarSize::Regular.height(window) + Space::Medium.size()) * 2.0;
        let to = Bounds::new(point((width + column) / 2.0 - pad - length, top), extent);
        let text = div().max_w(available).typeset(Type::Body, window).child(words.clone());
        h_flex().w_full().justify_end().child(flight.words(text, from, to, same, !fits, cx))
    }
}
