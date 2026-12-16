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
    Stateful, Styled, StyledImage as _, TestSupportExt as _, WeakEntity, Window, div, img, px,
};
use image::ImageDecoder as _;
use image::metadata::Orientation;
use image_view::PixelSize;
use look::{Hand as _, IconSizing as _, Shaped as _, Typeset as _};
use protocol::attachment::{Attachment, Bitmap, MediaType, describe_size};
use protocol::model::Seq;

use crate::images_that_open::{self, Drawable, Picture};
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

/// Big enough to recognise a screenshot, small enough that a prompt with several doesn't push the reply off screen.
const THUMBNAIL_HEIGHT: f32 = 120.0;
const THUMBNAIL_MAX_WIDTH: f32 = 320.0;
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
        match size_of(&bytes) {
            Some(size) => {
                let image = Drawable::Undecoded(Arc::new(Image::from_bytes(bitmap_format(bitmap), bytes)));
                Loaded::Ready(Picture { image, size })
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

pub fn bitmap_format(bitmap: Bitmap) -> ImageFormat {
    match bitmap {
        Bitmap::Png => ImageFormat::Png,
        Bitmap::Jpeg => ImageFormat::Jpeg,
        Bitmap::Gif => ImageFormat::Gif,
        Bitmap::Webp => ImageFormat::Webp,
    }
}

/// An image's size, which a photo's orientation can turn.
pub(crate) fn size_of(bytes: &[u8]) -> Option<PixelSize> {
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    (width > 0 && height > 0).then_some(if turned {
        PixelSize::new(height, width)
    } else {
        PixelSize::new(width, height)
    })
}

pub(crate) struct Carried {
    attachment: Attachment,
    key: ItemKey,
    /// `None` for an image nobody has asked the hub for yet, and for a file that isn't an image.
    picture: Option<Loaded>,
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
    let images = images.into_iter().map(|file| thumbnail(file, window, cx));
    let files = files.into_iter().map(|file| {
        let card = file_card(file.key.element("file"), &file.attachment, window);
        if file.attachment.media_type == MediaType::Text
            && let Some(open) = links.and_then(|links| links.attachment.clone())
        {
            let attachment = file.attachment.clone();
            card.hand().on_click(move |_, _, cx| open(&attachment, cx))
        } else {
            card
        }
    });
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

pub(crate) fn whole(file: &Carried, window: &Window, cx: &App) -> AnyElement {
    let Some(picture) = ready(file) else { return not_ready(file, window, cx) };
    images_that_open::whole(frame(file, cx), picture)
}

fn thumbnail(file: &Carried, window: &Window, cx: &App) -> AnyElement {
    let Some(picture) = ready(file) else { return not_ready(file, window, cx) };
    let shape = picture.size.shape();
    let drawn = img(picture.image.inline()).size_full().object_fit(ObjectFit::Cover);
    images_that_open::opening(frame(file, cx), picture)
        .h(px(THUMBNAIL_HEIGHT))
        .w(px((THUMBNAIL_HEIGHT * shape).clamp(32.0, THUMBNAIL_MAX_WIDTH)))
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

pub fn file_card(id: impl Into<ElementId>, attachment: &Attachment, window: &Window) -> Card {
    let name = attachment.name.clone();
    Card::new()
        .id(id)
        .small()
        .corners(look::Corner::Control)
        .when_some(look::tooltip_words(name.clone(), window), Card::tooltip)
        .media(AttachmentMedia::new().child(Icon::new(IconName::FileText).sized(look::IconSize::Large, window)))
        .content(
            AttachmentContent::new()
                .title(AttachmentTitle::new(name))
                .description(AttachmentDescription::new(describe_size(attachment.size_bytes))),
        )
}
