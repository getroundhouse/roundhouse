//! Show the first prompt’s attachments while the chat opens.
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, ElementId, IntoElement as _, ObjectFit, ParentElement as _, Styled as _, StyledImage as _, Window,
    deferred, div, img, px,
};
use look::{Corner, Shaped as _};

use super::{Flight, Part};
use crate::attached::{SentPreview, THUMBNAIL_HEIGHT, item, sent_file, thumbnail_width};

impl SentPreview {
    pub fn draw(&self, flight: Flight, beside_image: bool, window: &Window, cx: &App) -> Div {
        let target = self.target.clone();
        let to = target.get();
        let wrapper = div().relative().flex_none().max_w_full().on_prepaint(move |b, _, _| target.set(b));
        let part = if self.image() { Part::Image } else { Part::File { beside_image } };
        let (at, opacity) = flight.place(part, self.from.unwrap_or(to), to, self.from.is_none());
        let traveling = to.size.width > px(0.0) && at != to;
        let id = ElementId::Name(format!("starting-file-{}", self.file.id).into());
        let (slot, content) = if let Some((image, size)) = &self.picture {
            let slot = wrapper.w(px(thumbnail_width(*size))).h(px(THUMBNAIL_HEIGHT));
            let image = item(id, &self.file, window)
                .size_full()
                .when(traveling, |d| d.w(at.size.width).h(at.size.height))
                .corners(Corner::Control)
                .overflow_hidden()
                .border(look::EDGE)
                .border_color(look::colors(cx).edge)
                .bg(look::colors(cx).inset)
                .child(img(image.clone()).size_full().object_fit(ObjectFit::Contain));
            (slot, image)
        } else {
            (wrapper, sent_file(id, &self.file, window))
        };
        // Measure the destination before showing a moving item there.
        let measured = to.size.width > px(0.0) || !flight.moving();
        let content = content.opacity(if measured { opacity * flight.pending() } else { 0.0 });
        if traveling {
            let moving = content.relative().left(at.left() - to.left()).top(at.top() - to.top());
            slot.child(deferred(moving).into_any_element())
        } else {
            slot.child(content)
        }
    }
}
