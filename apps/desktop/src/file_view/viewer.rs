use std::path::PathBuf;

use client_core::unsaved_edit::State;
use client_core::{Hub, Round};
use code_view::CodeView;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    TestSupportExt as _, Window, div,
};
use image_view::{ImageView, Placed, fitted};
use protocol::model::{ChangeSummary, FileVersion, Observed, WorkspaceId};
use tempfile::TempPath;
use transcript::Document;

use super::contents::Contents;
use super::following::Following;
use super::preview::{FilePreview, is_markdown};
use crate::SaveFile;
use crate::file_header::file_header;
use crate::file_image::FileImage;
use crate::shared_choice::Chosen;

pub struct FileView {
    pub(super) hub: Hub,
    pub(super) round: Round,
    pub(super) workspace_id: WorkspaceId,
    pub path: Option<SharedString>,
    pub(super) contents: Contents,
    /// Where an image zooms and moves. It keeps the zoom as a file is read again, as where its lines are scrolled to
    /// is kept.
    pub(super) zoomed: Entity<ImageView>,
    pub(super) focus: FocusHandle,
    /// The window it's drawn in, which a file's lines are shown with once they've been read.
    pub(super) window: AnyWindowHandle,
    /// Counts the reads asked for, so only the newest answer is shown, but for a text read with the lines shown,
    /// which the edit takes by its ticket.
    pub(super) reads: u64,
    /// The hash of what was last read of the file, so an image, a video, a drawing's picture or a Markdown file's
    /// rendering isn't made again of the same bytes. The lines' text is the edit's.
    pub(super) shown: Option<u64>,
    pub(super) following: Following,
    pub(super) document: Entity<Document>,
    /// A turn ended since the pictures a Markdown file points to were read, which are read again once the tab is in
    /// front with the file rendered.
    pictures_behind: bool,
    pub(super) linked_line: Option<std::num::NonZeroU32>,
    /// If its worker is on the hub's machine, which the app's hub may be on, so a video can be opened where it is.
    pub(super) worktree_here: Option<PathBuf>,
    /// It goes once the next copy comes, or with the tab.
    pub(super) copy: Option<TempPath>,
    pub(super) _releasing: Subscription,
    _choosing: Subscription,
    /// The bar says the zoom, so it's drawn again as that changes.
    _zooming: Subscription,
}

/// The keyboard goes to a file's lines while they show, so they can be selected, copied and scrolled from it.
impl Focusable for FileView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.lines_shown(cx) {
            Some(lines) => lines.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl FileView {
    pub fn new(
        hub: Hub,
        workspace_id: WorkspaceId,
        window: AnyWindowHandle,
        links: transcript::FileLinks,
        cx: &mut Context<Self>,
    ) -> Self {
        let releasing = cx.on_release(|t, cx| {
            if let Some(image) = t.contents.image() {
                image.release(cx);
            }
        });
        let zoomed = cx.new(|_| ImageView::new());
        let document = cx.new(|cx| Document::of_worktree(hub.clone(), workspace_id.clone(), cx).with_file_links(links));
        Self {
            round: hub.round(),
            hub,
            workspace_id,
            path: None,
            contents: Contents::Loading,
            _zooming: cx.observe(&zoomed, |_, _, cx| cx.notify()),
            zoomed,
            focus: cx.focus_handle(),
            window,
            reads: 0,
            shown: None,
            following: Following::default(),
            document,
            pictures_behind: false,
            linked_line: None,
            worktree_here: None,
            copy: None,
            _releasing: releasing,
            _choosing: cx.observe_global::<Chosen<FilePreview>>(Self::preview_changed),
        }
    }

    pub fn set_worktree_here(&mut self, worktree: Option<PathBuf>) {
        self.worktree_here = worktree;
    }

    /// A video playing stops where it was, and one the app couldn't play is read again, in case the old connection was
    /// why, as is a picture a Markdown file points to.
    fn caught_up_again(&mut self, cx: &mut Context<Self>) {
        let round = self.hub.round();
        if std::mem::replace(&mut self.round, round) == round {
            return;
        }
        self.document.update(cx, Document::caught_up_again);
        if let Contents::Video(video) = &self.contents
            && !video.stop_for_new_connection(cx)
        {
            self.shown = None;
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn unshown_reason(&self) -> Option<String> {
        let Contents::Instead(why) = &self.contents else { return None };
        Some(why.said())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown_text(&self, cx: &App) -> Option<String> {
        Some(self.contents.lines()?.read(cx).text().to_string())
    }

    /// What the file's bar says of what's typed in its lines.
    #[cfg(any(test, feature = "testing"))]
    pub fn says_of_what_s_typed(&self) -> Option<&'static str> {
        self.says_of_typing()
    }

    /// Whether something typed in the file's lines isn't saved, which quitting saves first.
    pub fn has_unsaved(&self) -> bool {
        self.typed().is_some_and(|state| state != State::Saved)
    }

    /// The viewer of the file's lines, while they show rather than its picture or its rendered Markdown.
    pub fn lines_shown(&self, cx: &App) -> Option<Entity<CodeView>> {
        match &self.contents {
            Contents::Lines(_) if self.shows_rendered(cx) => None,
            Contents::Drawing(..) if self.previewed(cx) => None,
            Contents::Lines(editing) | Contents::Drawing(_, editing) => Some(editing.lines.clone()),
            Contents::Loading | Contents::Image(_) | Contents::Video(_) | Contents::Instead(_) => None,
        }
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

    /// What the bar says of the zoom, as `50%`, while an image shows, once it's been drawn.
    pub fn zoom_said(&self, cx: &App) -> Option<String> {
        self.contents.zoomed().and_then(|_| self.zoomed.read(cx).zoom_said())
    }

    /// What the picture shown says it is, while one is.
    #[cfg(any(test, feature = "testing"))]
    pub fn shown_image(&self, cx: &App) -> Option<String> {
        match &self.contents {
            Contents::Image(image) => Some(image.describe()),
            Contents::Drawing(image, _) if self.previewed(cx) => Some(image.describe()),
            _ => None,
        }
    }

    /// Shows the file at `path`, dropping what's typed in the one that shows, which [`FileView::leave`] says when it
    /// can be. `changes` is the summary of the workspace's changes, which [`FileView::take_summary`] then follows.
    pub fn show(
        &mut self,
        path: Option<SharedString>,
        changes: Option<&Observed<ChangeSummary>>,
        cx: &mut Context<Self>,
    ) {
        if self.path != path {
            self.path = path;
            self.linked_line = None;
            self.following.showing(self.held_in(changes));
            // Another file's pictures are read as it's drawn.
            self.pictures_behind = false;
            // So what's being read of the file before is dropped when it comes, and isn't kept for nothing.
            self.reads += 1;
            self.set_contents(self.reads, Contents::Loading, None, None, cx);
            self.zoomed.update(cx, ImageView::start_over);
            self.read(cx);
        }
        cx.notify();
    }

    /// A turn ended, or the workspace shows again, so the file is read where the summary of the workspace's changes
    /// doesn't say what shows is what's there. It keeps what's shown, and where it's scrolled to, until it's read, and
    /// then changes only what changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.caught_up_again(cx);
        // Even when the summary says the file is as it shows, since it says nothing of the pictures it points to.
        self.pictures_behind = true;
        self.catch_up_pictures(cx);
        if self.following.refresh(self.contents.merging_read()) {
            self.read(cx);
        }
    }

    /// Whether the tab is in front, while which a summary reads the file, and as it comes in front, it catches up.
    pub fn set_in_front(&mut self, in_front: bool, cx: &mut Context<Self>) {
        if self.following.set_in_front(in_front, self.contents.merging_read()) {
            self.read(cx);
        }
        self.catch_up_pictures(cx);
    }

    /// Sets what's shown, of the file's `version`, only if `read` is the newest read. Says whether it was.
    pub(super) fn set_contents(
        &mut self,
        read: u64,
        contents: Contents,
        shown: Option<u64>,
        version: Option<FileVersion>,
        cx: &mut Context<Self>,
    ) -> bool {
        if read != self.reads {
            return false;
        }
        let was = std::mem::replace(&mut self.contents, contents);
        self.release_unless_shown(was.image(), cx);
        if let Some(image) = self.contents.zoomed() {
            let (picture, size) = (image.picture(), image.size);
            self.zoomed.update(cx, |zoomed, cx| zoomed.show(picture, size, cx));
        }
        self.shown = shown;
        self.following.shows(version);
        cx.notify();
        true
    }

    /// A drawing highlighted once it's shown plain keeps its picture.
    pub(super) fn release_unless_shown(&self, image: Option<&FileImage>, cx: &mut App) {
        if let Some(image) = image
            && self.contents.image().is_none_or(|image_now| !image_now.is(image))
        {
            image.release(cx);
        }
    }

    pub(super) fn header(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let path = self.path.as_ref()?;
        let about = |said: String| div().flex_none().text_color(look::colors(cx).text_muted).child(said);
        let typed = self.says_of_typing().map(|says| about(says.to_string()).id("file-saving").test_support());
        let end = match &self.contents {
            Contents::Image(image) => Some(
                h_flex()
                    .gap(look::Space::Large)
                    .child(about(image.describe()))
                    .children(self.zoom_said(cx).map(about))
                    .child(ImageView::zoom_switch(&self.zoomed, cx))
                    .into_any_element(),
            ),
            Contents::Drawing(image, _) => Some(
                h_flex()
                    .gap(look::Space::Large)
                    .child(about(image.describe()))
                    .child(self.preview_switch(cx))
                    .into_any_element(),
            ),
            Contents::Video(video) => Some(about(video.describe()).into_any_element()),
            Contents::Lines(_) if is_markdown(path) => Some(self.preview_switch(cx)),
            _ => None,
        };
        let end = match (typed, end) {
            (Some(typed), Some(end)) => {
                Some(h_flex().gap(look::Space::Large).child(typed).child(end).into_any_element())
            }
            (typed, end) => typed.map(IntoElement::into_any_element).or(end),
        };
        let options = self.lines_shown(cx).map(|_| crate::long_lines::menu());
        Some(file_header(path, None, end.into_iter().chain(options), window, cx))
    }
}

impl FileView {
    /// The keyboard stays on what's drawn: in the lines while they show, and otherwise on the view itself, so a
    /// Markdown file's source has it once it's chosen, and its rendering once that is. It moves only while the view has
    /// it, and is left in the lines, or their find bar, while they show.
    pub(super) fn place_the_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_the_keyboard(window, cx) {
            return;
        }
        match self.lines_shown(cx) {
            Some(lines) if !lines.read(cx).has_the_keyboard(window, cx) => window.focus(&lines.focus_handle(cx), cx),
            Some(_) => {}
            None => window.focus(&self.focus, cx),
        }
    }

    /// Whether the view, or what's in it, has the keyboard. What it drew last time may be gone from the window's last
    /// frame by the time a choice is followed, so the lines and the rendering are asked as well.
    fn has_the_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
            || self.document.focus_handle(cx).is_focused(window)
            || self.contents.lines().is_some_and(|lines| lines.read(cx).has_the_keyboard(window, cx))
    }

    /// Something that changed outside the window, such as a choice every file shares, is followed in it just after.
    pub(super) fn in_window(
        &self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (handle, this) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |t, cx| then(t, window, cx));
            });
        });
    }

    pub(super) fn catch_up_pictures(&mut self, cx: &mut Context<Self>) {
        if self.pictures_behind && self.following.in_front() && self.shows_rendered(cx) {
            self.pictures_behind = false;
            self.document.update(cx, Document::read_images_again);
        }
    }

    fn shows_rendered(&self, cx: &App) -> bool {
        self.path.as_deref().is_some_and(is_markdown) && self.previewed(cx)
    }
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.contents {
            Contents::Loading => look::nothing_to_show("Loading…").into_any_element(),
            Contents::Image(_) => div().flex_1().w_full().min_h_0().child(self.zoomed.clone()).into_any_element(),
            Contents::Drawing(image, _) if self.previewed(cx) => drawing(image),
            Contents::Video(video) => video.drawn(window, cx),
            Contents::Instead(why) => look::nothing_to_show(why.said()).into_any_element(),
            Contents::Lines(_) if self.shows_rendered(cx) => self.document.clone().into_any_element(),
            Contents::Lines(editing) | Contents::Drawing(_, editing) => v_flex()
                .flex_1()
                .w_full()
                .min_h_0()
                .children(self.blocked_bar(cx))
                .child(div().id("file-lines").flex_1().w_full().min_h_0().child(editing.lines.clone()).test_support())
                .into_any_element(),
        };
        v_flex()
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            // Greyed out in the File menu where nothing can be typed.
            .when(self.lines_shown(cx).is_some(), |view| {
                view.on_action(cx.listener(|t, _: &SaveFile, _, cx| t.save(cx)))
            })
            .when(self.contents.zoomed().is_some(), |root| ImageView::hearing_keys(&self.zoomed, root))
            .size_full()
            .children(self.header(window, cx))
            .child(body)
    }
}

/// Where a file's lines leave ⌘[ and ⌘] to Back and Forward.
pub(crate) const KEY_CONTEXT: &str = "FileTab";

fn drawing(image: &FileImage) -> AnyElement {
    let (image, size) = (image.clone(), image.size);
    let room = fitted(size, Placed::Middle, move |scale, cx| image.whole(scale, cx));
    div().flex_1().w_full().min_h_0().p(look::Space::XLarge).child(room.size_full()).into_any_element()
}
