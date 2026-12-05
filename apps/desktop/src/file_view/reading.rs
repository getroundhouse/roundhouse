//! A file read again that hasn't changed is left as it shows, colours and all.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use client_core::ClientError;
use code_view::{CodeView, Colours, Lines};
use gpui_kit::{AppContext as _, AsyncApp, Context, SharedString, SvgRenderer, WeakEntity, Window};
use protocol::attachment::{MediaType, describe_size};
use protocol::client::ErrorCode;
use protocol::client::files::WorkspaceFileRead;
use protocol::model::FileContents;
use transcript::{VideoPlayer, VideoSource};

use super::preview::{is_drawing, is_markdown};
use super::video::FileVideo;
use super::{Contents, FileView};
use crate::file_image::FileImage;

pub(crate) enum Read {
    Text(String),
    Image(MediaType, Vec<u8>),
    /// None of its bytes are read until it's shown.
    Video(MediaType, u64),
    Instead(Unshown),
    /// The connection was lost, so what's shown stays, and the file is read again on the next connection.
    Lost,
}

pub(crate) enum Unshown {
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

impl FileView {
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else { return };
        self.reads += 1;
        let (read, hub, id, shown) = (self.reads, self.hub.clone(), self.workspace_id.clone(), self.shown);
        let renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let asked = WorkspaceFileRead { id: id.clone(), path: path.to_string() };
            let reading = hub.clone();
            let contents = cx.background_spawn(async move { reading.call(asked) }).await;
            match what_it_gives(contents) {
                Read::Lost => {}
                Read::Instead(why) => {
                    let _ = this.update(cx, |t, cx| t.set_contents(read, Contents::Instead(why), None, cx));
                }
                Read::Image(media_type, data) => show_image(&this, cx, read, shown, media_type, data).await,
                Read::Video(media_type, bytes) => {
                    let source = VideoSource::Worktree { hub, workspace: id, path: path.to_string() };
                    show_video(&this, cx, read, shown, media_type, bytes, source).await;
                }
                Read::Text(text) => show_text(&this, cx, read, shown, &path, text, renderer).await,
            }
        })
        .detach();
    }
}

pub(crate) fn what_it_gives(contents: Result<FileContents, ClientError>) -> Read {
    match contents {
        Err(ClientError::Disconnected) => Read::Lost,
        Ok(FileContents::Text { text }) if text.is_empty() => Read::Instead(Unshown::Empty),
        Ok(FileContents::Text { text }) => Read::Text(text),
        Ok(FileContents::Image { media_type, data }) => Read::Image(media_type, data.into_vec()),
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
    read: u64,
    shown: Option<u64>,
    media_type: MediaType,
    data: Vec<u8>,
) {
    let decoded = cx.background_spawn(async move {
        let hash = hash(&data);
        (shown != Some(hash)).then(|| (hash, FileImage::read(media_type, &data, hash)))
    });
    let Some((hash, image)) = decoded.await else { return };
    let contents = image.map_or(Contents::Instead(Unshown::Unreadable), Contents::Image);
    let _ = this.update(cx, |t, cx| t.set_contents(read, contents, Some(hash), cx));
}

/// Shows a video, known only by its kind and its size, so a video read again whose kind and size are the same is taken
/// to be the same, and keeps playing where it is.
async fn show_video(
    this: &WeakEntity<FileView>,
    cx: &mut AsyncApp,
    read: u64,
    shown: Option<u64>,
    media_type: MediaType,
    bytes: u64,
    source: VideoSource,
) {
    let hash = hash(format!("{media_type:?} {bytes}").as_bytes());
    if shown == Some(hash) {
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
    let _ = this.update(cx, |t, cx| t.set_contents(read, Contents::Video(contents), Some(hash), cx));
}

async fn show_text(
    this: &WeakEntity<FileView>,
    cx: &mut AsyncApp,
    read: u64,
    shown: Option<u64>,
    path: &SharedString,
    text: String,
    drawn_with: SvgRenderer,
) {
    let drawing = is_drawing(path);
    let colours = Colours::Language(look::language(path).to_string().into());
    let read_text = cx.background_spawn(async move {
        let hash = hash(text.as_bytes());
        if shown == Some(hash) {
            return None;
        }
        let drawn = if drawing { FileImage::drawn(text.as_bytes(), hash, drawn_with) } else { None };
        Some((hash, Lines::new(text, colours), drawn))
    });
    let Some((hash, lines, drawn)) = read_text.await else { return };
    let Ok(window) = this.read_with(cx, |t, _| t.window) else { return };
    let rendered = lines.text();
    let _ = cx.update_window(window, |_, window, cx| {
        let _ = this.update(cx, |t, cx| {
            if is_markdown(path) && t.reads == read {
                t.document.update(cx, |document, cx| document.show(path.clone(), rendered, cx));
            }
            t.show_lines(read, lines, drawn, hash, window, cx);
        });
    });
}

impl FileView {
    /// Lines read again show in the viewer they showed in, which changes only what changed. An SVG that can't be
    /// drawn shows only as its lines.
    fn show_lines(
        &mut self,
        read: u64,
        lines: Lines,
        drawn: Option<FileImage>,
        hash: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if read != self.reads {
            return;
        }
        let viewer = match self.contents.lines() {
            Some(viewer) => viewer.clone(),
            None => cx.new(|cx| CodeView::new(window, cx)),
        };
        viewer.update(cx, |viewer, cx| viewer.show(lines, window, cx));
        let contents = match drawn {
            Some(image) => Contents::Drawing(image, viewer.clone()),
            None => Contents::Lines(viewer.clone()),
        };
        self.set_contents(read, contents, Some(hash), cx);
        self.place_the_keyboard(window, cx);
    }
}

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
