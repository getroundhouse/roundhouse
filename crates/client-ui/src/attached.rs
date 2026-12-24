//! Files waiting to go with a prompt, in the composer and in its draft.

use std::io::Cursor;
use std::sync::Arc;

use client_core::{Drafts, FileToSend, FilesFor, Hub, NotAttached, ReadBack};
use gpui_kit::component::IconName;
use gpui_kit::component::attachment::AttachmentGroup;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, ElementId, Image, ImageFormat, ImageSource, InteractiveElement as _, ObjectFit,
    ParentElement, Stateful, StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt, Window,
    div, img, px,
};
use image::ImageDecoder as _;
use image::metadata::Orientation;
use image_view::PixelSize;
use look::{ButtonKind, ChipKind, ChipSize, ControlSize, Corner, Shaped as _, Space, Tooltipped as _};
use protocol::attachment::{Attachment, Bitmap, MAX_PER_PROMPT, MediaType, describe_size};
use protocol::model::AttachmentId;
use protocol::prompt::PromptProblem;

struct Attached {
    file: FileToSend,
    preview: Option<(Arc<Image>, PixelSize)>,
    /// `None` until the hub has been given it for a draft.
    kept_for: Option<FilesFor>,
}

impl Attached {
    /// Keeps the file's ID, so one handed back after a failed send isn't added to the session twice.
    fn new(file: FileToSend) -> Self {
        // A drawing goes as text, and is a chip in the prompt, so it's one here too.
        let preview = file.attachment.media_type.bitmap().and_then(|bitmap| {
            let size = image_size(&file.data)?;
            let image = Image::from_bytes(bitmap_format(bitmap), file.data.clone());
            Some((Arc::new(image), size))
        });
        Self { file, preview, kept_for: None }
    }

    fn name(&self) -> &str {
        &self.file.attachment.name
    }
}

/// What's attached, in the order it came, never more than a prompt can carry.
#[derive(Default)]
pub struct Attachments(Vec<Attached>);

impl Attachments {
    pub fn add(&mut self, file: FileToSend) -> Result<(), String> {
        self.push(Attached::new(file))
    }

    fn push(&mut self, file: Attached) -> Result<(), String> {
        if self.0.len() >= MAX_PER_PROMPT {
            let name = file.name();
            return Err(format!("Couldn't attach {name}: {}", PromptProblem::TooManyFiles));
        }
        self.0.push(file);
        Ok(())
    }

    /// Puts `files` back before any added since. Says why for each that didn't fit.
    pub fn put_back(&mut self, files: Vec<FileToSend>) -> Vec<String> {
        self.put_first(files.into_iter().map(Attached::new).collect())
    }

    pub fn bring_back(&mut self, files: Vec<FileToSend>, kept_for: &FilesFor) -> Vec<String> {
        let kept = |file| Attached { kept_for: Some(kept_for.clone()), ..Attached::new(file) };
        self.put_first(files.into_iter().map(kept).collect())
    }

    fn put_first(&mut self, files: Vec<Attached>) -> Vec<String> {
        let since = std::mem::take(&mut self.0);
        files.into_iter().chain(since).filter_map(|file| self.push(file).err()).collect()
    }

    pub fn append(&mut self, other: Attachments) -> Vec<String> {
        other.0.into_iter().filter_map(|file| self.push(file).err()).collect()
    }

    pub fn remove(&mut self, id: &AttachmentId) -> Option<FilesFor> {
        let at = self.0.iter().position(|file| &file.file.attachment.id == id)?;
        self.0.remove(at).kept_for
    }

    pub fn retain(&mut self, keep: impl Fn(&AttachmentId) -> bool) {
        self.0.retain(|file| keep(&file.file.attachment.id));
    }

    /// A draft can add files on another device between files already here.
    pub fn order_as(&mut self, ids: &[AttachmentId]) {
        self.0.sort_by_key(|file| ids.iter().position(|id| *id == file.file.attachment.id).unwrap_or(ids.len()));
    }

    /// Give the hub each file once, before keeping a draft that names it.
    pub fn keep(&mut self, drafts: &Drafts, kept_for: &FilesFor) {
        for file in &mut self.0 {
            if file.kept_for.as_ref() != Some(kept_for) {
                file.kept_for = Some(kept_for.clone());
                drafts.attach(kept_for.clone(), file.file.clone());
            }
        }
    }

    pub fn given_for<'a>(&'a self, kept_for: &'a FilesFor) -> impl Iterator<Item = AttachmentId> + 'a {
        let given = self.0.iter().filter(move |file| file.kept_for.as_ref() == Some(kept_for));
        given.map(|file| file.file.attachment.id.clone())
    }

    pub fn ids(&self) -> impl Iterator<Item = AttachmentId> + '_ {
        self.0.iter().map(|file| file.file.attachment.id.clone())
    }

    pub fn take(&mut self) -> Vec<FileToSend> {
        std::mem::take(&mut self.0).into_iter().map(|attached| attached.file).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|file| file.name().to_string()).collect()
    }

    pub fn row<T: 'static>(
        &self,
        group: &'static str,
        window: &Window,
        cx: &mut Context<T>,
        remove: impl Fn(&mut T, &AttachmentId, &mut Context<T>) + Clone + 'static,
    ) -> Option<AttachmentGroup> {
        if self.0.is_empty() {
            return None;
        }
        let items = self
            .0
            .iter()
            .map(|attached| {
                let file = &attached.file.attachment;
                let id = file.id.clone();
                let element = ElementId::Name(format!("attached-{id}").into());
                let button = (element.clone(), "remove");
                let remove = remove.clone();
                let remove = cx.listener(move |t, _, _, cx| remove(t, &id, cx));
                let item = item(element, file, window);
                if let Some((image, size)) = &attached.preview {
                    const GROUP: &str = "draft-image";
                    let preview = preview(image.clone().into(), *size, ChipSize::Regular, window, cx);
                    let remove = look::icon_button(button, ButtonKind::Edged, ControlSize::Small, IconName::Close)
                        .accessibility_label(format!("Remove {}", file.name))
                        .keeps_its_press()
                        .shown_while_over(GROUP)
                        .on_click(remove);
                    item.relative()
                        .group(GROUP)
                        // Leave a portrait image visible under a touch button, which never disappears.
                        .when(look::Input::of(window) == look::Input::Touch, |item| {
                            item.pr(ControlSize::Small.height(window) - Space::Small.size())
                        })
                        .child(preview)
                        .child(div().absolute().top_0().right_0().child(remove))
                } else {
                    item.child(file_chip(file, ChipSize::Regular).on_remove(button, remove))
                }
            })
            .map(TestSupportExt::test_support);
        Some(AttachmentGroup::new(group).items_start().gap(Space::Small).children(items))
    }
}

pub fn joined(back: String, since: &str) -> String {
    if since.trim().is_empty() { back } else { format!("{back}\n\n{since}") }
}

/// For an image already encoded in a format the agent can read.
pub fn pasted_image(image: Image) -> Result<FileToSend, NotAttached> {
    let name = format!("Pasted image.{}", image.format.extension());
    FileToSend::checked(&name, MediaType::sniff(&image.bytes), image.bytes)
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
pub fn image_size(bytes: &[u8]) -> Option<PixelSize> {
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

fn item(id: ElementId, file: &Attachment, window: &Window) -> Stateful<Div> {
    let tooltip = format!("{} · {}", file.name, describe_size(file.size_bytes));
    div().id(id).flex().flex_none().max_w_full().aria_label(file.name.clone()).says(tooltip, window)
}

fn file_chip(file: &Attachment, size: ChipSize) -> look::Chip {
    look::chip(ChipKind::File, size, file.name.clone()).gives_way()
}

pub fn sent_file(id: ElementId, file: &Attachment, window: &Window) -> Stateful<Div> {
    item(id, file, window).child(file_chip(file, ChipSize::Regular))
}

/// Only an open edit needs previews. Keep the file's name visible when its image isn't available.
pub fn queued_files(
    files: &[Attachment],
    mut picture: impl FnMut(&AttachmentId) -> Option<(ImageSource, PixelSize)>,
    window: &Window,
    cx: &App,
) -> Option<AttachmentGroup> {
    if files.is_empty() {
        return None;
    }
    let items = files
        .iter()
        .map(|file| {
            if let Some((image, size)) = picture(&file.id) {
                let id = ElementId::Name(format!("queued-image-{}", file.id).into());
                item(id, file, window).child(preview(image, size, ChipSize::Small, window, cx))
            } else {
                let id = ElementId::Name(format!("queued-file-{}", file.id).into());
                item(id, file, window).child(file_chip(file, ChipSize::Small))
            }
        })
        .map(TestSupportExt::test_support);
    Some(AttachmentGroup::new("queued-attachments").gap(Space::Small).children(items))
}

fn preview(image: ImageSource, size: PixelSize, chip: ChipSize, window: &Window, cx: &App) -> Div {
    const DRAFT_HEIGHT: f32 = 64.0;
    let (height, width, corner) = match chip {
        ChipSize::Small => {
            let height = f32::from(chip.height(window));
            (height, (height * size.shape()).round().clamp(height, 34.0), Corner::InlineControl)
        }
        ChipSize::Regular => (DRAFT_HEIGHT, (DRAFT_HEIGHT * size.shape()).round().clamp(24.0, 160.0), Corner::Control),
    };
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .corners(corner)
        .border(look::EDGE)
        .border_color(look::colors(cx).control_edge)
        .overflow_hidden()
        .child(img(image).size_full().object_fit(ObjectFit::Contain))
}

pub fn read_back<T: 'static>(
    hub: Hub,
    kept_for: FilesFor,
    files: Vec<Attachment>,
    then: impl FnOnce(&mut T, ReadBack, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) {
    cx.spawn(async move |this, cx| {
        let read = cx.background_spawn(async move { hub.read_back(&kept_for, files) }).await;
        let _ = this.update(cx, |t, cx| then(t, read, cx));
    })
    .detach();
}
