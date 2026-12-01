use super::markdown::{MarkdownView, is_markdown};
use super::video::FileVideo;
use super::{lines, reading};
use crate::file_header::file_header;
use crate::file_image::{FileImage, Placed, fitted};
use crate::shared_choice::{Chosen, chosen, switch};
use client_core::{Hub, Round};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ListHorizontalSizingBehavior, ParentElement as _, Pixels, Render, SharedString, Styled as _, StyledText,
    Subscription, UniformListScrollHandle, Window, div, px, uniform_list,
};
use lines::Lines;
use look::Typeset as _;
use protocol::model::WorkspaceId;
use reading::Unshown;
use std::path::PathBuf;
use tempfile::TempPath;
use transcript::Document;

/// The height of a file's lines, the same as a diff's, so the two read alike.
pub(crate) fn line_height() -> Pixels {
    look::CodeLines::File.height()
}

pub(super) enum Contents {
    Loading,
    Lines(Lines),
    Image(FileImage),
    Video(FileVideo),
    Instead(Unshown),
}

pub struct FileView {
    pub(super) hub: Hub,
    pub(super) round: Round,
    pub(super) workspace_id: WorkspaceId,
    pub path: Option<SharedString>,
    pub(super) contents: Contents,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) focus: FocusHandle,
    /// Counts the reads asked for, so only the newest answer is shown.
    pub(super) reads: u64,
    pub(super) shown: Option<u64>,
    pub(super) document: Entity<Document>,
    /// If its worker is on the hub's machine, which the app's hub may be on, so a video can be opened where it is.
    pub(super) worktree_here: Option<PathBuf>,
    /// It goes with the next, or with the tab.
    pub(super) copy: Option<TempPath>,
    pub(super) _releasing: Subscription,
    _choosing: Subscription,
}

impl Focusable for FileView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileView {
    pub fn new(hub: Hub, workspace_id: WorkspaceId, cx: &mut Context<Self>) -> Self {
        let releasing = cx.on_release(|t, cx| {
            if let Contents::Image(image) = &t.contents {
                image.release(cx);
            }
        });
        Self {
            round: hub.round(),
            hub,
            workspace_id,
            path: None,
            contents: Contents::Loading,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            reads: 0,
            shown: None,
            document: cx.new(Document::new),
            worktree_here: None,
            copy: None,
            _releasing: releasing,
            _choosing: cx.observe_global::<Chosen<MarkdownView>>(|_, cx| cx.notify()),
        }
    }

    pub fn set_worktree_here(&mut self, worktree: Option<PathBuf>) {
        self.worktree_here = worktree;
    }

    /// A video playing stops where it was, and one the app couldn't play is read again, in case the old connection was
    /// why.
    fn caught_up_again(&mut self, cx: &mut Context<Self>) {
        let round = self.hub.round();
        if std::mem::replace(&mut self.round, round) == round {
            return;
        }
        if let Contents::Video(video) = &self.contents
            && !video.stop_for_new_connection(cx)
        {
            self.shown = None;
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn failure(&self) -> Option<String> {
        let Contents::Instead(Unshown::Failed(message)) = &self.contents else { return None };
        Some(message.clone())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown_text(&self) -> Option<String> {
        let Contents::Lines(lines) = &self.contents else { return None };
        Some(lines.lines.iter().map(|line| line.text.as_ref()).collect::<Vec<_>>().join("\n"))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn rendered(&self, cx: &App) -> Option<String> {
        self.shows_rendered(cx).then(|| self.document.read(cx).copied_whole())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown_video(&self) -> Option<(String, bool)> {
        let Contents::Video(video) = &self.contents else { return None };
        Some((video.describe(), video.plays_here()))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn video_player(&self) -> Option<gpui_kit::Entity<transcript::VideoPlayer>> {
        let Contents::Video(video) = &self.contents else { return None };
        video.player()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown_image(&self) -> Option<String> {
        let Contents::Image(image) = &self.contents else { return None };
        Some(image.describe())
    }

    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            // So what's being read of the file before is dropped when it comes, and isn't kept for nothing.
            self.reads += 1;
            self.set_contents(self.reads, Contents::Loading, None, cx);
            self.scroll = UniformListScrollHandle::new();
            self.read(cx);
        }
        cx.notify();
    }

    /// Keeps what's shown, and where it's scrolled to, until it's read.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.caught_up_again(cx);
        self.read(cx);
    }

    /// Sets what's shown, only if `read` is the newest read. Says whether it was.
    pub(super) fn set_contents(
        &mut self,
        read: u64,
        contents: Contents,
        shown: Option<u64>,
        cx: &mut Context<Self>,
    ) -> bool {
        if read != self.reads {
            return false;
        }
        if let Contents::Image(image) = std::mem::replace(&mut self.contents, contents) {
            image.release(cx);
        }
        self.shown = shown;
        cx.notify();
        true
    }

    pub(super) fn draw_lines(&self, range: std::ops::Range<usize>, cx: &App) -> Vec<AnyElement> {
        let colors = look::colors(cx);
        let Contents::Lines(lines) = &self.contents else { return Vec::new() };
        let numbers = numbers_width(lines.lines.len());
        let foreground = colors.text;
        range
            .filter_map(|index| {
                let line = lines.lines.get(index)?;
                let text = StyledText::new(line.text.clone()).with_highlights(line.styles.iter().cloned());
                let row = h_flex()
                    .h(line_height())
                    .child(
                        div()
                            .flex_none()
                            .w(numbers)
                            .pr(look::Space::Large)
                            .text_right()
                            .text_color(colors.text_faint)
                            .child((index + 1).to_string()),
                    )
                    .child(
                        div().flex_none().pr(look::Space::Large).whitespace_nowrap().text_color(foreground).child(text),
                    );
                Some(row.into_any_element())
            })
            .collect()
    }

    pub(super) fn header(&self, cx: &App) -> Option<AnyElement> {
        let path = self.path.as_ref()?;
        let about = match &self.contents {
            Contents::Image(image) => Some(
                div().flex_none().text_color(look::colors(cx).text_muted).child(image.describe()).into_any_element(),
            ),
            Contents::Video(video) => Some(
                div().flex_none().text_color(look::colors(cx).text_muted).child(video.describe()).into_any_element(),
            ),
            Contents::Lines(_) if is_markdown(path) => Some(switch::<MarkdownView>(cx)),
            _ => None,
        };
        Some(file_header(path, None, about, cx))
    }
}

impl FileView {
    fn shows_rendered(&self, cx: &App) -> bool {
        self.path.as_deref().is_some_and(is_markdown) && chosen::<MarkdownView>(cx) == MarkdownView::Preview
    }
}

#[expect(clippy::cast_precision_loss, reason = "a line number has a handful of digits")]
pub(crate) fn numbers_width(lines: usize) -> Pixels {
    let digits = lines.max(1).to_string().len().max(3);
    px(digits as f32 * 8. + 20.)
}

impl Render for FileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.contents {
            Contents::Loading => look::nothing_to_show("Loading…").into_any_element(),
            Contents::Image(image) => picture(image),
            Contents::Video(video) => video.drawn(cx),
            Contents::Instead(why) => look::nothing_to_show(why.said()).into_any_element(),
            Contents::Lines(_) if self.shows_rendered(cx) => self.document.clone().into_any_element(),
            Contents::Lines(lines) => {
                uniform_list("file-lines", lines.lines.len(), cx.processor(|t, range, _, cx| t.draw_lines(range, cx)))
                    .track_scroll(&self.scroll)
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(Some(lines.widest))
                    .flex_1()
                    .w_full()
                    .py(look::Space::XSmall)
                    .typeset_code(cx)
                    .into_any_element()
            }
        };
        v_flex().track_focus(&self.focus).size_full().children(self.header(cx)).child(body)
    }
}

fn picture(image: &FileImage) -> AnyElement {
    let (image, covers) = (image.clone(), (image.width, image.height));
    let room = fitted(covers, Placed::Middle, move |scale, cx| image.whole(scale, cx));
    div().flex_1().w_full().min_h_0().p(look::Space::XLarge).child(room.size_full()).into_any_element()
}
