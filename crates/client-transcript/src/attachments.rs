//! An image's bytes come from the hub the first time a row draws it, and stay for as long as the transcript does.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use client_ui::attached::{THUMBNAIL_HEIGHT, bitmap_format, image_size, sent_file, thumbnail_width};
use client_ui::{ImageFile, ImageMenu};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, Image, InteractiveElement, IntoElement, ObjectFit, ParentElement, Stateful,
    StatefulInteractiveElement as _, Styled, StyledImage as _, TestSupportExt, WeakEntity, Window, div, img, px,
};
use look::{Hand as _, Shaped as _, Typeset as _};
use protocol::attachment::{Attachment, Bitmap, MediaType};
use protocol::model::Seq;

use crate::images_that_open::{self, Drawable, Picture};
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

/// For an image whose size isn't known yet: a screenshot of a wide window.
const THUMBNAIL_GUESSED_WIDTH: f32 = 190.0;

/// An image a prompt or a tool carries, as far as it's been read.
#[derive(Clone)]
pub(crate) enum Loaded {
    /// Asked for, and not back yet.
    Loading,
    Ready(Picture),
    /// The hub couldn't give it, or it couldn't be read.
    Unreadable,
}

impl Loaded {
    /// Reads only the image's header, for its size, and leaves decoding it to GPUI when it's drawn.
    pub(crate) fn read(bitmap: Bitmap, bytes: Vec<u8>) -> Loaded {
        match image_size(&bytes) {
            Some(size) => {
                let file = Arc::new(Image::from_bytes(bitmap_format(bitmap), bytes));
                Loaded::Ready(Picture { image: Drawable::Undecoded, size, file })
            }
            None => Loaded::Unreadable,
        }
    }

    /// As [`Picture::shrunk_to_draw`] says.
    pub(crate) fn shrunk_to_draw(self) -> Loaded {
        match self {
            Loaded::Ready(picture) => Loaded::Ready(picture.shrunk_to_draw()),
            Loaded::Loading | Loaded::Unreadable => self,
        }
    }

    pub(crate) fn fits_one_picture(&self) -> bool {
        match self {
            Loaded::Ready(picture) => image_view::fits_one_picture(picture.size),
            Loaded::Loading | Loaded::Unreadable => true,
        }
    }
}

pub(crate) struct Carried {
    attachment: Attachment,
    key: ItemKey,
    /// `None` for an image nobody has asked the hub for yet, and for a file that isn't an image.
    picture: Option<Loaded>,
}

pub(crate) fn carried<'a>(m: &Model, attachments: impl IntoIterator<Item = &'a Attachment>) -> Vec<Carried> {
    attachments.into_iter().map(|attachment| Carried::of(m, attachment)).collect()
}

impl Carried {
    pub(crate) fn of(m: &Model, attachment: &Attachment) -> Self {
        Self {
            picture: m.pictures.get(&attachment.id).cloned(),
            key: ItemKey::Attachment(attachment.id.clone()),
            attachment: attachment.clone(),
        }
    }
}

/// A queued or pending prompt has no row to measure yet.
pub(crate) fn fetch_missing<'a>(
    model: &Rc<RefCell<Model>>,
    this: &WeakEntity<Transcript>,
    seq: Option<Seq>,
    carried: impl IntoIterator<Item = &'a Carried>,
    cx: &mut App,
) {
    let missing = carried.into_iter().filter(|file| file.attachment.media_type.is_bitmap() && file.picture.is_none());
    for file in missing {
        model.borrow_mut().pictures.insert(file.attachment.id.clone(), Loaded::Loading);
        let (this, attachment) = (this.clone(), file.attachment.clone());
        cx.defer(move |cx| {
            let _ = this.update(cx, |t, cx| t.load_picture(seq, attachment, cx));
        });
    }
}

/// A drawing is a chip, as the agent is given it as text.
pub(crate) fn view(
    carried: &[Carried],
    links: Option<&crate::FileLinks>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    if carried.is_empty() {
        return None;
    }
    let (images, files): (Vec<&Carried>, Vec<&Carried>) =
        carried.iter().partition(|file| file.attachment.media_type.is_bitmap());
    let (has_images, has_files) = (!images.is_empty(), !files.is_empty());
    let images = images.into_iter().map(|file| thumbnail(file, window, cx));
    let files = files.into_iter().map(|file| {
        let card = sent_file(file.key.element("file"), &file.attachment, window);
        if file.attachment.media_type == MediaType::Text
            && let Some(open) = links.and_then(|links| links.attachment.clone())
        {
            let attachment = file.attachment.clone();
            card.hand().on_click(move |_, _, cx| open(&attachment, cx))
        } else {
            card
        }
    });
    let row = || h_flex().max_w_full().flex_wrap().gap(look::Space::Small);
    Some(
        v_flex()
            .max_w_full()
            .items_start()
            .gap(look::Space::Small)
            .when(has_images, |group| group.child(row().children(images)))
            .when(has_files, |group| group.child(row().children(files.map(TestSupportExt::test_support))))
            .into_any_element(),
    )
}

pub(crate) fn whole(file: &Carried, window: &Window, cx: &App) -> AnyElement {
    let Some(picture) = ready(file) else { return not_ready(file, window, cx) };
    let menu = menu(file, &picture);
    images_that_open::whole(frame(file, cx), picture, menu, window)
}

fn thumbnail(file: &Carried, window: &Window, cx: &App) -> AnyElement {
    let Some(picture) = ready(file) else { return not_ready(file, window, cx) };
    let width = thumbnail_width(picture.size);
    let drawn = img(picture.inline()).size_full().object_fit(ObjectFit::Contain);
    let menu = menu(file, &picture);
    images_that_open::opening(frame(file, cx).h(px(THUMBNAIL_HEIGHT)).w(px(width)).child(drawn), picture, menu, window)
}

fn menu(file: &Carried, picture: &Picture) -> ImageMenu {
    ImageMenu::new(ImageFile::new(file.attachment.name.clone(), picture.file.clone()))
}

fn frame(file: &Carried, cx: &App) -> Stateful<Div> {
    let colors = look::colors(cx);
    div()
        .id(file.key.element("picture"))
        .flex_none()
        .corners(look::Corner::Control)
        .overflow_hidden()
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
}

fn ready(file: &Carried) -> Option<Picture> {
    match &file.picture {
        Some(Loaded::Ready(picture)) => Some(picture.clone()),
        Some(Loaded::Loading | Loaded::Unreadable) | None => None,
    }
}

fn not_ready(file: &Carried, window: &Window, cx: &App) -> AnyElement {
    let unreadable = matches!(file.picture, Some(Loaded::Unreadable));
    frame(file, cx)
        .h(px(THUMBNAIL_HEIGHT))
        .w(px(THUMBNAIL_GUESSED_WIDTH))
        .flex()
        .items_center()
        .justify_center()
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).text_faint)
        .when(unreadable, |d| d.child(format!("Couldn't show {}", file.attachment.name)))
        .into_any_element()
}
