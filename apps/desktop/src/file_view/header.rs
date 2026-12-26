use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use image_view::ImageView;

use super::{Contents, FileView, FileViewEvent, is_markdown};
use crate::file_header;

impl FileView {
    pub(super) fn header(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let path = self.path()?;
        let about = |said: String| div().flex_none().text_color(look::colors(cx).text_muted).child(said);
        let typed = self.says_of_typing().map(|says| about(says.to_string()).id("file-saving").test_support());
        let (said, end) = match &self.contents {
            Contents::Image(image) => {
                (Some(image.describe()), Some(ImageView::zoom_control(&self.zoomed, cx).into_any_element()))
            }
            Contents::Drawing(image, _) => (Some(image.describe()), Some(self.preview_switch(cx))),
            Contents::Video(video) => (Some(video.describe()), None),
            Contents::Lines(_) if is_markdown(path) => (None, Some(self.preview_switch(cx))),
            _ => (None, None),
        };
        let lines_show = self.lines_shown(cx).is_some();
        // So File and Diff stay put. An SVG's file and diff both show lines or neither does, so they line up without.
        let keeps_room = self.following.changed() && matches!(self.contents, Contents::Loading | Contents::Lines(_));
        let options = (lines_show || keeps_room).then(|| crate::long_lines::menu(lines_show, window));
        let mode = self.following.changed().then(|| {
            let view = cx.weak_entity();
            let to_diff = move |cx: &mut App| {
                let _ = view.update(cx, |_, cx| cx.emit(FileViewEvent::Diff));
            };
            file_header::mode(true, to_diff).into_any_element()
        });
        let typed = typed.map(IntoElement::into_any_element);
        let tools: Vec<_> = typed.into_iter().chain(end).chain(mode).chain(options).collect();
        let tools = (!tools.is_empty()).then(|| file_header::tools().children(tools));
        // A file the changes list is one git doesn't ignore, as one added by force, which no read has said since.
        let ignored = self.ignored && !self.following.changed();
        let machine = self.outside().then(|| self.machine.clone());
        let named = file_header::Named { path, ignored, renamed: None, machine };
        Some(file_header::header(named, said, tools, window, cx).into_any_element())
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
