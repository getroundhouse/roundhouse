//! An image's bytes come from the hub the first time a row draws it, and stay for as long as the transcript does.

use std::cell::RefCell;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::attachment::{
    Attachment as Card, AttachmentContent, AttachmentDescription, AttachmentMedia, AttachmentTitle,
};
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Stateful, Styled, StyledImage as _, TestSupportExt as _, WeakEntity, div, img, px,
};
use image::ImageDecoder as _;
use image::metadata::Orientation;
use look::{IconSizing as _, Shaped as _, Typeset as _, pixels};
use protocol::attachment::{Attachment, MediaType, describe_size};
use protocol::model::Seq;

use crate::images_that_open::{self, Held};
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

/// Big enough to recognise a screenshot, small enough that a prompt with several doesn't push the reply off screen.
const THUMBNAIL_HEIGHT: f32 = 120.;
const THUMBNAIL_MAX_WIDTH: f32 = 320.;
/// For an image whose size isn't known yet: a screenshot of a wide window.
const THUMBNAIL_GUESSED_WIDTH: f32 = 190.;

#[derive(Clone)]
pub(crate) enum Picture {
    /// Asked for, and not back yet.
    Loading,
    /// `width` and `height` are its pixels, the way it's drawn.
    Ready { image: Held, width: u32, height: u32 },
    /// The hub couldn't give it, or it couldn't be read.
    Unreadable,
}

impl Picture {
    /// Reads only the image's header, for its size, and leaves decoding it to GPUI when it's drawn.
    pub(crate) fn read(media_type: MediaType, bytes: Vec<u8>) -> Picture {
        let Some(format) = image_format(media_type) else { return Picture::Unreadable };
        match size_of(&bytes) {
            Some((width, height)) => {
                Picture::Ready { image: Held::Carried(Arc::new(Image::from_bytes(format, bytes))), width, height }
            }
            None => Picture::Unreadable,
        }
    }

    /// With a smaller copy to draw in the chat, if it's too big to draw as one picture. Decoding it takes a while, so
    /// it's for a background thread.
    pub(crate) fn drawable(self) -> Picture {
        match self {
            Picture::Ready { image, width, height } => {
                Picture::Ready { image: image.drawable((width, height)), width, height }
            }
            Picture::Loading | Picture::Unreadable => self,
        }
    }

    pub(crate) fn fits_one_picture(&self) -> bool {
        match self {
            Picture::Ready { width, height, .. } => image_view::fits_one_picture((*width, *height)),
            Picture::Loading | Picture::Unreadable => true,
        }
    }
}

pub fn image_format(media_type: MediaType) -> Option<ImageFormat> {
    match media_type {
        MediaType::Png => Some(ImageFormat::Png),
        MediaType::Jpeg => Some(ImageFormat::Jpeg),
        MediaType::Gif => Some(ImageFormat::Gif),
        MediaType::Webp => Some(ImageFormat::Webp),
        MediaType::Svg => Some(ImageFormat::Svg),
        MediaType::Text | MediaType::Webm | MediaType::Mp4 | MediaType::Mov | MediaType::Other | MediaType::Unknown => {
            None
        }
    }
}

/// An image's width and height, which a photo's orientation can swap.
pub(crate) fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    (width > 0 && height > 0).then_some(if turned { (height, width) } else { (width, height) })
}

pub(crate) struct Carried {
    attachment: Attachment,
    key: ItemKey,
    /// `None` for an image nobody has asked the hub for yet, and for a file that isn't an image.
    picture: Option<Picture>,
}

pub(crate) fn carried<'a>(m: &Model, attachments: impl IntoIterator<Item = &'a Attachment>) -> Vec<Carried> {
    attachments
        .into_iter()
        .map(|attachment| Carried {
            picture: m.pictures.get(&attachment.id).cloned(),
            key: ItemKey::Attachment(attachment.id.clone()),
            attachment: attachment.clone(),
        })
        .collect()
}

/// `seq` is the row's, to measure it again when one arrives, and `None` for a prompt that's pending, when every image
/// is already here.
pub(crate) fn fetch_missing<'a>(
    model: &Rc<RefCell<Model>>,
    this: &WeakEntity<Transcript>,
    seq: Option<Seq>,
    carried: impl IntoIterator<Item = &'a Carried>,
    cx: &mut App,
) {
    let missing = carried.into_iter().filter(|file| file.attachment.media_type.is_bitmap() && file.picture.is_none());
    for file in missing {
        model.borrow_mut().pictures.insert(file.attachment.id.clone(), Picture::Loading);
        let (this, attachment) = (this.clone(), file.attachment.clone());
        cx.defer(move |cx| {
            let _ = this.update(cx, |t, cx| t.load_picture(seq, attachment, cx));
        });
    }
}

/// A drawing is a chip, as the agent is given it as text.
pub(crate) fn view(carried: &[Carried], cx: &App) -> Option<AnyElement> {
    if carried.is_empty() {
        return None;
    }
    let (images, files): (Vec<&Carried>, Vec<&Carried>) =
        carried.iter().partition(|file| file.attachment.media_type.is_bitmap());
    let images = images.into_iter().map(|file| thumbnail(file, cx));
    let files =
        files.into_iter().map(|file| file_card(file.key.element("file"), &file.attachment, cx).into_any_element());
    Some(
        h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(look::Space::Small)
            .children(images)
            .children(files)
            .into_any_element(),
    )
}

pub(crate) fn whole(file: &Carried, cx: &App) -> AnyElement {
    let Some((image, width, height)) = ready(file) else { return not_ready(file, cx) };
    images_that_open::whole(frame(file, cx), image, (width, height))
}

fn thumbnail(file: &Carried, cx: &App) -> AnyElement {
    let Some((image, width, height)) = ready(file) else { return not_ready(file, cx) };
    let shape = pixels(width) / pixels(height);
    let drawn = img(image.inline()).size_full().object_fit(ObjectFit::Cover);
    images_that_open::opening(frame(file, cx), image, (width, height))
        .h(px(THUMBNAIL_HEIGHT))
        .w(px((THUMBNAIL_HEIGHT * shape).clamp(32., THUMBNAIL_MAX_WIDTH)))
        .child(drawn)
        .test_support()
        .into_any_element()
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

fn ready(file: &Carried) -> Option<(Held, u32, u32)> {
    match &file.picture {
        Some(Picture::Ready { image, width, height }) => Some((image.clone(), *width, *height)),
        Some(Picture::Loading | Picture::Unreadable) | None => None,
    }
}

fn not_ready(file: &Carried, cx: &App) -> AnyElement {
    let unreadable = matches!(file.picture, Some(Picture::Unreadable));
    frame(file, cx)
        .h(px(THUMBNAIL_HEIGHT))
        .w(px(THUMBNAIL_GUESSED_WIDTH))
        .flex()
        .items_center()
        .justify_center()
        .typeset(look::Type::Detail)
        .text_color(look::colors(cx).text_faint)
        .when(unreadable, |d| d.child(format!("Couldn't show {}", file.attachment.name)))
        .into_any_element()
}

pub fn file_card(id: impl Into<ElementId>, attachment: &Attachment, cx: &App) -> Card {
    let name = attachment.name.clone();
    Card::new()
        .id(id)
        .small()
        .corners(look::Corner::Control)
        .when_some(look::tooltip_words(name.clone(), cx), Card::tooltip)
        .media(AttachmentMedia::new().child(Icon::new(IconName::FileText).sized(look::IconSize::Large)))
        .content(
            AttachmentContent::new()
                .title(AttachmentTitle::new(name))
                .description(AttachmentDescription::new(describe_size(attachment.size_bytes))),
        )
}
