//! Files waiting to go with a prompt, in the composer and in its draft.

use std::sync::Arc;

use client_core::{Drafts, FileToSend, FilesFor, Hub, NotAttached, ReadBack};
use gpui_kit::component::attachment::{
    Attachment as Card, AttachmentContent, AttachmentDescription, AttachmentGroup, AttachmentMedia, AttachmentTitle,
};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AppContext as _, Axis, Context, ElementId, Image, ImageFormat, ParentElement, Window};
use look::{IconSizing as _, Shaped as _};
use protocol::attachment::{Attachment, Bitmap, MAX_PER_PROMPT, MediaType, describe_size};
use protocol::model::AttachmentId;
use protocol::prompt::PromptProblem;

struct Attached {
    file: FileToSend,
    preview: Option<Arc<Image>>,
    /// `None` until the hub has been given it for a draft.
    kept_for: Option<FilesFor>,
}

impl Attached {
    /// Keeps the file's ID, so one handed back after a failed send isn't added to the session twice.
    fn new(file: FileToSend) -> Self {
        // A drawing goes as text, and is a chip in the prompt, so it's one here too.
        let preview = (file.attachment.media_type.bitmap())
            .map(|bitmap| Arc::new(Image::from_bytes(bitmap_format(bitmap), file.data.clone())));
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

    /// Each tile's remove button calls `remove` with its file's ID. The caller pads it, to line up with what's typed.
    pub fn tiles<T: 'static>(
        &self,
        group: &'static str,
        window: &Window,
        cx: &mut Context<T>,
        remove: impl Fn(&mut T, &AttachmentId, &mut Context<T>) + Clone + 'static,
    ) -> Option<AttachmentGroup> {
        if self.0.is_empty() {
            return None;
        }
        let tiles = self.0.iter().map(|attached| {
            let attachment = &attached.file.attachment;
            let (id, element) = (attachment.id.clone(), ElementId::Name(format!("attached-{}", attachment.id).into()));
            let remove = remove.clone();
            let remove = cx.listener(move |t, _, _, cx| remove(t, &id, cx));
            match &attached.preview {
                Some(preview) => Card::new()
                    .id(element)
                    .small()
                    .corners(look::Corner::Control)
                    .when_some(look::tooltip_words(attachment.name.clone(), window), Card::tooltip)
                    .axis(Axis::Vertical)
                    .media(AttachmentMedia::new().src(preview.clone()))
                    .on_remove(remove),
                None => file_card(element, attachment, window).on_remove(remove),
            }
        });
        Some(AttachmentGroup::new(group).children(tiles))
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
