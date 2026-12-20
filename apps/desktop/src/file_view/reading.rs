//! A file read again that hasn't changed is left as it shows, colours and all. While its lines show, each text read
//! goes to what's typed in them, which takes it in, but for one read anew for a linked line.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Arc;

use client_core::ClientError;
use client_core::unsaved_edit::{self as edit, Ticket};
use code_view::{Colours, Lines};
use gpui_kit::{AppContext as _, AsyncApp, Context, SharedString, SvgRenderer, WeakEntity, Window};
use protocol::attachment::{MediaType, describe_size};
use protocol::client::ErrorCode;
use protocol::client::files::WorkspaceFileRead;
use protocol::model::{ChangeSummary, FileContents, FilePath, FileVersion, Observed};
use transcript::{VideoPlayer, VideoSource};

use super::preview::{is_drawing, is_markdown};
use super::video::FileVideo;
use super::{Contents, FileView};
use crate::file_image::FileImage;
use crate::review::Held;

pub(crate) enum Read {
    Text(String),
    Image(MediaType, Vec<u8>),
    /// None of its bytes are read until it's shown.
    Video(MediaType, u64),
    Instead(Unshown),
    /// The connection was lost, so what's shown stays, and the file is read again on the next connection. A save
    /// that waited for it goes on.
    Lost,
}

pub(crate) enum Unshown {
    /// Said only of a side of an image's diff, since the file tab shows an empty file as a line to type in.
    Empty,
    Binary,
    TooBig(u64),
    Gone,
    Failed(String),
    Unreadable,
    Text,
    Video,
}

impl Unshown {
    pub(crate) fn said(&self) -> String {
        match self {
            Unshown::Empty => "This file is empty".to_string(),
            Unshown::Binary => "This file isn't text, so it can't be shown".to_string(),
            Unshown::TooBig(bytes) => format!("This file is too big to show, at {}", describe_size(*bytes)),
            Unshown::Gone => "This file isn't there now".to_string(),
            Unshown::Failed(message) => format!("Couldn't read the file: {message}"),
            Unshown::Unreadable => "This image couldn't be read".to_string(),
            Unshown::Text => "This file is text, not an image".to_string(),
            Unshown::Video => "This file is a video, not an image".to_string(),
        }
    }
}

/// A read of the file, and what's known as it's asked for.
#[derive(Clone, Copy)]
struct Asked {
    read: u64,
    /// The hash of what was last read.
    shown: Option<u64>,
    /// The edit's ticket, while the file's lines show.
    edit: Option<Ticket>,
}

/// A text read, as it's taken in.
struct Taken {
    came: Came,
    picture: Picture,
    hash: u64,
    version: Option<FileVersion>,
}

/// A file's text read, for lines shown for the first time, or for the edit of the lines that show.
enum Came {
    New(Box<Lines>),
    Again(Arc<str>),
}

/// A drawing's picture, from the text read.
enum Picture {
    /// The text is what it was drawn from.
    AsItIs,
    Drawn(FileImage),
    /// Not a drawing, or one that can't be drawn.
    None,
}

impl FileView {
    /// Reads the file again where the summary says the worktree holds something else at its path than what shows, as
    /// [`super::following`] says.
    pub fn take_summary(&mut self, changes: Option<&Observed<ChangeSummary>>, cx: &mut Context<Self>) {
        let had_diff = self.following.changed();
        if self.following.summary(self.held_in(changes), self.contents.merging_read()) {
            self.read(cx);
        }
        if self.following.changed() != had_diff {
            cx.notify();
        }
    }

    pub(super) fn held_in(&self, changes: Option<&Observed<ChangeSummary>>) -> Option<Held> {
        let FilePath::Worktree(path) = self.file.as_ref()? else { return None };
        match changes? {
            Observed::Current { value } | Observed::AsOf { value, .. } => Some(Held::at(value, path)),
            Observed::NotKnown | Observed::Unknown => None,
        }
    }

    /// Reads the file again, or, while what's typed in it is being saved, once the save is answered.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        match self.contents.editing_mut() {
            Some(editing) => {
                let steps = editing.edit.read_again();
                self.follow(steps, cx);
            }
            None => self.read_with(None, cx),
        }
    }

    /// Reads the file, for the edit, as asked for with `ticket`, while the lines show. While a read is out, it's read
    /// once more as that one lands, through the edit, whose newer ticket answers what it waits for.
    pub(super) fn read_with(&mut self, ticket: Option<Ticket>, cx: &mut Context<Self>) {
        let Some(path) = self.file.clone() else { return };
        if !self.following.ask(self.reads + 1) {
            return;
        }
        self.reads += 1;
        let asked = Asked { read: self.reads, shown: self.shown, edit: ticket };
        let (hub, id, renderer) = (self.hub.clone(), self.workspace_id.clone(), cx.svg_renderer());
        let file = WorkspaceFileRead { id: id.clone(), path: path.clone() };
        cx.spawn(async move |this, cx| {
            let reading = hub.clone();
            let read = cx.background_spawn(async move { reading.call(file) }).await;
            if let Ok(file) = &read {
                let ignored = file.ignored;
                let _ = this.update(cx, |t, cx| t.said_ignored(asked.read, ignored, cx));
            }
            let contents = read.map(|file| file.contents);
            let version = contents.as_ref().ok().and_then(FileContents::version).cloned();
            match what_it_gives(contents) {
                Read::Lost => {
                    let _ = this.update(cx, |t, cx| t.not_read(asked, cx));
                }
                Read::Instead(why) => {
                    let _ = this.update(cx, |t, cx| t.show_instead(asked, Contents::Instead(why), None, None, cx));
                }
                Read::Image(media_type, data) => show_image(&this, cx, asked, media_type, data, version).await,
                Read::Video(media_type, bytes) => {
                    let source = VideoSource::Worktree { hub, workspace: id, path: path.as_str().to_owned() };
                    show_video(&this, cx, asked, media_type, bytes, source).await;
                }
                Read::Text(text) => show_text(&this, cx, asked, &path, text, version, renderer).await,
            }
            let _ = this.update(cx, |t, cx| t.landed(asked, cx));
        })
        .detach();
    }

    /// Whatever the read found, whether or not it shows, so the next can go.
    fn landed(&mut self, asked: Asked, cx: &mut Context<Self>) {
        let merging = self.contents.editing().and_then(|editing| editing.edit.merging());
        let merging = merging.and_then(|(ticket, read)| (Some(ticket) == asked.edit).then_some(read));
        if self.following.landed(asked.read, merging) {
            self.read(cx);
        }
    }

    /// A read found what shows already, of `version`.
    fn found_unchanged(&mut self, asked: Asked, version: Option<FileVersion>) {
        if asked.read == self.reads && asked.edit.is_none() {
            self.following.shows(version);
        }
    }

    /// Shows what a read gives in place of the lines, if the edit says nothing typed is lost.
    fn show_instead(
        &mut self,
        asked: Asked,
        contents: Contents,
        shown: Option<u64>,
        version: Option<FileVersion>,
        cx: &mut Context<Self>,
    ) {
        if let Some(editing) = self.contents.editing_mut() {
            let Some(ticket) = asked.edit else { return };
            let path = self.file.as_ref().map_or("", FilePath::as_str);
            let steps = editing.edit.read(ticket, edit::Read::NotText(why_not_text(path, &contents)));
            if !self.follow(steps, cx) {
                return;
            }
        }
        self.set_contents(asked.read, contents, shown, version, cx);
    }

    /// The connection went before the read was answered, so a save that waits for it goes on without it.
    fn not_read(&mut self, asked: Asked, cx: &mut Context<Self>) {
        let (Some(editing), Some(ticket)) = (self.contents.editing_mut(), asked.edit) else { return };
        let steps = editing.edit.read(ticket, edit::Read::Failed);
        self.follow(steps, cx);
    }
}

/// Why a file read as `contents` can't be saved to, worded as the worker words a save it refuses.
fn why_not_text(path: &str, contents: &Contents) -> String {
    match contents {
        Contents::Instead(Unshown::TooBig(_)) => format!("{path} is too big to read"),
        Contents::Instead(Unshown::Gone) => format!("{path} isn't there"),
        Contents::Instead(Unshown::Failed(why)) => format!("{path} can't be read: {why}"),
        Contents::Instead(Unshown::Binary | Unshown::Unreadable | Unshown::Empty | Unshown::Text | Unshown::Video)
        | Contents::Loading
        | Contents::Lines(_)
        | Contents::Image(_)
        | Contents::Drawing(..)
        | Contents::Video(_) => format!("{path} isn't text"),
    }
}

pub(crate) fn what_it_gives(contents: Result<FileContents, ClientError>) -> Read {
    match contents {
        Err(ClientError::Disconnected) => Read::Lost,
        Ok(FileContents::Text { text, .. }) => Read::Text(text),
        Ok(FileContents::Image { media_type, data, .. }) => Read::Image(media_type, data.into_vec()),
        Ok(FileContents::Video { media_type, bytes }) => Read::Video(media_type, bytes),
        Ok(FileContents::Binary | FileContents::Unknown) => Read::Instead(Unshown::Binary),
        Ok(FileContents::TooBig { bytes }) => Read::Instead(Unshown::TooBig(bytes)),
        Err(ClientError::Api(e)) if e.code == ErrorCode::NotFound => Read::Instead(Unshown::Gone),
        Err(e) => Read::Instead(Unshown::Failed(client_core::refusals::reason(&e))),
    }
}

async fn show_image(
    this: &WeakEntity<FileView>,
    cx: &mut AsyncApp,
    asked: Asked,
    media_type: MediaType,
    data: Vec<u8>,
    version: Option<FileVersion>,
) {
    let decoded = cx.background_spawn(async move {
        let hash = hash(&data);
        (asked.shown != Some(hash)).then(|| (hash, FileImage::read(media_type, &data, hash)))
    });
    let Some((hash, image)) = decoded.await else {
        let _ = this.update(cx, |t, _| t.found_unchanged(asked, version));
        return;
    };
    let contents = image.map_or(Contents::Instead(Unshown::Unreadable), Contents::Image);
    let _ = this.update(cx, |t, cx| t.show_instead(asked, contents, Some(hash), version, cx));
}

/// Shows a video, known only by its kind and its size, so a video read again whose kind and size are the same is taken
/// to be the same, and keeps playing where it is.
async fn show_video(
    this: &WeakEntity<FileView>,
    cx: &mut AsyncApp,
    asked: Asked,
    media_type: MediaType,
    bytes: u64,
    source: VideoSource,
) {
    let hash = hash(format!("{media_type:?} {bytes}").as_bytes());
    if asked.shown == Some(hash) {
        return;
    }
    let reading = source.clone();
    let still =
        cx.background_spawn(
            async move { if media_type == MediaType::Webm { transcript::still(&reading) } else { None } },
        );
    let contents = if let Some(still) = still.await {
        let player = cx.new(|cx| VideoPlayer::new(source, still, cx));
        cx.update(|cx| FileVideo::playing(media_type, bytes, player, cx))
    } else {
        // An MP4 or a QuickTime file, or a WebM the app can't play, such as one in AV1, which the system's player may.
        let about = cx.background_spawn(async move { source.about().unwrap_or_default() }).await;
        FileVideo::elsewhere(media_type, bytes, about)
    };
    let _ = this.update(cx, |t, cx| t.show_instead(asked, Contents::Video(contents), Some(hash), None, cx));
}

async fn show_text(
    this: &WeakEntity<FileView>,
    cx: &mut AsyncApp,
    asked: Asked,
    path: &FilePath,
    text: String,
    version: Option<FileVersion>,
    drawn_with: SvgRenderer,
) {
    let drawing = is_drawing(path.as_str());
    let colours = Colours::Language(look::language(path.as_str()).to_string().into());
    let read_text = cx.background_spawn(async move {
        let hash = hash(text.as_bytes());
        let unchanged = asked.shown == Some(hash);
        let picture = if unchanged {
            Picture::AsItIs
        } else if drawing {
            FileImage::drawn(text.as_bytes(), hash, drawn_with).map_or(Picture::None, Picture::Drawn)
        } else {
            Picture::None
        };
        let rendered = (!unchanged).then(|| SharedString::from(text.clone()));
        let came = match asked.edit {
            Some(_) => Came::Again(text.into()),
            None => Came::New(Box::new(Lines::new(text, colours))),
        };
        (hash, came, picture, rendered)
    });
    let (hash, came, picture, rendered) = read_text.await;
    let Ok(window) = this.read_with(cx, |t, _| t.window) else { return };
    let _ = cx.update_window(window, |_, window, cx| {
        let _ = this.update(cx, |t, cx| {
            if let Some(rendered) = rendered.filter(|_| is_markdown(path.as_str()) && t.reads == asked.read) {
                t.document.update(cx, |document, cx| document.show(path.clone(), rendered, cx));
            }
            t.take_text(asked, Taken { came, picture, hash, version }, window, cx);
        });
    });
}

impl FileView {
    /// Lines read for the first time show, and a text read again goes to the edit of the lines that show, which takes
    /// it in under what's typed. An SVG that can't be drawn shows only as its lines.
    fn take_text(&mut self, asked: Asked, taken: Taken, window: &mut Window, cx: &mut Context<Self>) {
        let Taken { came, picture, hash, version } = taken;
        match came {
            Came::New(lines) if asked.read == self.reads => {
                if self.keeps_its_lines(&lines, version.as_ref(), cx) {
                    return;
                }
                let editing = self.lines_to_type_in(*lines, window, cx);
                let contents = match picture {
                    Picture::Drawn(image) => Contents::Drawing(image, editing),
                    Picture::AsItIs | Picture::None => Contents::Lines(editing),
                };
                self.set_contents(asked.read, contents, Some(hash), version, cx);
                self.mark_linked_line(cx);
                self.place_the_keyboard(window, cx);
            }
            Came::New(_) => {}
            Came::Again(text) => {
                let (Some(editing), Some(ticket)) = (self.contents.editing_mut(), asked.edit) else { return };
                let steps = editing.edit.read(ticket, edit::Read::Text(text, version));
                self.follow(steps, cx);
                // Only the newest read's picture, so an older one answered late doesn't take its place.
                if asked.read == self.reads {
                    self.draw_again(picture, hash, cx);
                }
            }
        }
    }

    /// A drawing typed in shows the picture of the text read, or only its lines where that can't be drawn.
    fn draw_again(&mut self, picture: Picture, hash: u64, cx: &mut Context<Self>) {
        let image = match picture {
            Picture::AsItIs => return,
            Picture::Drawn(image) => Some(image),
            Picture::None => None,
        };
        let was = std::mem::replace(&mut self.contents, Contents::Loading);
        let (editing, was_image) = match was {
            Contents::Lines(editing) => (editing, None),
            Contents::Drawing(image, editing) => (editing, Some(image)),
            other @ (Contents::Loading | Contents::Image(_) | Contents::Video(_) | Contents::Instead(_)) => {
                self.contents = other;
                return;
            }
        };
        self.contents = match image {
            Some(image) => Contents::Drawing(image, editing),
            None => Contents::Lines(editing),
        };
        self.release_unless_shown(was_image.as_ref(), cx);
        self.shown = Some(hash);
        cx.notify();
    }
}

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
