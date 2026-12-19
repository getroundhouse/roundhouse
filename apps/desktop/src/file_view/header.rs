use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, TestSupportExt as _,
    Window, div,
};
use image_view::ImageView;

use super::{Contents, FileView, FileViewEvent, is_markdown};
use crate::file_header;

impl FileView {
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
        let options = self.lines_shown(cx).map(|_| crate::long_lines::menu());
        let mut tools = file_header::tools().children(typed).children(end);
        if self.following.changed() {
            let view = cx.weak_entity();
            tools = tools.child(file_header::mode(true, move |cx| {
                let _ = view.update(cx, |_, cx| cx.emit(FileViewEvent::Diff));
            }));
        }
        // A file the changes list is one git doesn't ignore, as one added by force, which no read has said since.
        let ignored = self.ignored && !self.following.changed();
        let named = file_header::Named { path, ignored, note: None };
        Some(file_header::header(named, None, tools.children(options), window, cx).into_any_element())
    }

    /// What the read numbered `read` says of whether git ignores the file, if it's the newest, whether or not what
    /// it read shows.
    pub(super) fn said_ignored(&mut self, read: u64, ignored: bool, cx: &mut Context<Self>) {
        if read == self.reads && self.ignored != ignored {
            self.ignored = ignored;
            cx.notify();
        }
    }
}
