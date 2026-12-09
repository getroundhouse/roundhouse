use std::collections::HashMap;
use std::sync::Arc;

use client_core::{Hub, Round};
use gpui_kit::component::text::MarkdownExtensions;
use gpui_kit::{
    App, AppContext as _, Entity, Image, ImageCacheError, ImageFormat, ImageSource, RenderImage, SharedUri,
    SvgRenderer, WeakEntity, Window,
};
use image_view::PixelSize;
use parking_lot::Mutex;
use protocol::attachment::{ImageKind, MediaType};
use protocol::client::files::WorkspaceFileRead;
use protocol::event::LinkedImage;
use protocol::model::{FileContents, Seq, SessionId};

use super::sources::{ReadFrom, Source, embedded};
use super::{drawings, drawn};
use crate::attachments::{bitmap_format, size_of};
use crate::diagrams::{self, NotDrawn};
use crate::images_that_open::{Decoded, Picture};
use crate::transcript::Transcript;
use crate::videos::{Still, VideoPlayer, VideoSource, still};

/// `W` is what waits for one, such as the row of a transcript, which is told when it comes. Cheap to clone.
pub(crate) struct LinkedImages<W>(pub(super) Arc<Shared<W>>);

impl<W> Clone for LinkedImages<W> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

pub(crate) trait Waiter: Copy + PartialEq + Send + Sync + 'static {}

impl<W: Copy + PartialEq + Send + Sync + 'static> Waiter for W {}

pub(super) struct Shared<W> {
    pub(super) reads: ReadFrom,
    pub(super) hub: Hub,
    /// The hub's round as of the last catch up, so what couldn't be read is asked for again once on each new one.
    pub(super) round: Mutex<Round>,
    pub(super) images: Mutex<HashMap<Source, Linked<W>>>,
    pub(super) arrived: Arrived<W>,
}

type Arrived<W> = Box<dyn Fn(Vec<W>, &mut App) + Send + Sync>;

pub(super) enum Linked<W> {
    Loading(Vec<W>),
    Ready(Picture<Decoded>),
    /// Plays where it's drawn alone, and its still is drawn anywhere else.
    Video(Entity<VideoPlayer>, Picture<Decoded>),
    /// It couldn't be read, so it's not asked for again until a new connection has caught up.
    Unreadable,
    /// A diagram that can't be drawn, which nothing changes, since it's drawn from its text.
    NotDrawn(NotDrawn),
}

impl<W> Linked<W> {
    fn drawn(&self) -> Option<Arc<RenderImage>> {
        match self {
            Linked::Ready(picture) | Linked::Video(_, picture) => Some(picture.image.drawn().clone()),
            Linked::Loading(_) | Linked::Unreadable | Linked::NotDrawn(_) => None,
        }
    }
}

impl LinkedImages<Seq> {
    /// Each of whose rows is measured again when one it waited for comes.
    pub(crate) fn of_transcript(hub: Hub, session: SessionId, transcript: WeakEntity<Transcript>) -> Self {
        Self::new(hub, ReadFrom::Chat(session), move |waiting, cx| {
            let _ = transcript.update(cx, |transcript, cx| {
                for seq in waiting {
                    transcript.remeasure(seq, cx);
                }
            });
        })
    }
}

impl<W: Waiter> LinkedImages<W> {
    pub(crate) fn new(hub: Hub, reads: ReadFrom, arrived: impl Fn(Vec<W>, &mut App) + Send + Sync + 'static) -> Self {
        let (images, round) = (Mutex::new(HashMap::new()), Mutex::new(hub.round()));
        Self(Arc::new(Shared { reads, hub, round, images, arrived: Box::new(arrived) }))
    }

    /// Asks again for what couldn't be read, in case the connection was why, and stops each video playing, since what
    /// it was reading went with the last connection. Its owner calls this whenever it's told something changed.
    pub(crate) fn caught_up_again(&self, cx: &mut App) {
        let round = self.0.hub.round();
        if std::mem::replace(&mut *self.0.round.lock(), round) == round {
            return;
        }
        let mut players = Vec::new();
        self.0.images.lock().retain(|source, linked| match linked {
            Linked::Video(player, _) => {
                players.push(player.clone());
                true
            }
            Linked::Unreadable => matches!(source, Source::Diagram(..)),
            Linked::Ready(..) | Linked::Loading(_) | Linked::NotDrawn(_) => true,
        });
        for player in players {
            player.update(cx, VideoPlayer::stop_for_new_connection);
        }
    }

    /// Reads each image in the worktree again, showing it as it was until it comes, and forgets each that couldn't be
    /// read, so it's asked for again as it's next drawn. Its owner calls this when the worktree may have changed.
    pub(crate) fn read_again(&self, cx: &mut App) {
        let mut again = Vec::new();
        self.0.images.lock().retain(|source, linked| {
            if !matches!(source, Source::Worktree { .. }) {
                return true;
            }
            match linked {
                Linked::Ready(_) => again.push(source.clone()),
                Linked::Unreadable => return false,
                Linked::Loading(_) | Linked::Video(..) | Linked::NotDrawn(_) => {}
            }
            true
        });
        for source in again {
            self.load(source, cx);
        }
    }

    /// Lets go of each picture on the GPU, for an owner that's done with them, such as a document showing another file.
    /// One drawn again goes back on.
    pub(crate) fn release(&self, cx: &mut App) {
        let pictures: Vec<_> = self.0.images.lock().values().filter_map(Linked::drawn).collect();
        cx.defer(move |cx| {
            for picture in pictures {
                cx.drop_image(picture, None);
            }
        });
    }

    pub(crate) fn drawing(
        &self,
        waiter: W,
        kept: &[LinkedImage],
        extensions: MarkdownExtensions,
    ) -> MarkdownExtensions {
        drawn::to_draw(self, waiter, kept, extensions)
    }

    /// `None` while it loads, if it can't be shown, or if it isn't one that's drawn.
    pub(super) fn ready(&self, uri: &str, kept: &[LinkedImage], waiter: W, cx: &mut App) -> Option<Picture<Decoded>> {
        self.drawn(&self.0.reads.source(uri, kept)?, waiter, cx)?.ok()
    }

    /// An error if it can't be shown, or `None` while it loads, which it starts doing the first time it's asked for.
    pub(super) fn drawn(
        &self,
        source: &Source,
        waiter: W,
        cx: &mut App,
    ) -> Option<Result<Picture<Decoded>, ImageCacheError>> {
        if let Err(e) = self.image(source, waiter, cx)? {
            return Some(Err(e));
        }
        match self.0.images.lock().get(source) {
            Some(Linked::Ready(picture) | Linked::Video(_, picture)) => Some(Ok(picture.clone())),
            _ => None,
        }
    }

    /// Why the diagram drawn from `source` isn't drawn, when it isn't, and something says why.
    pub(super) fn not_drawn(&self, source: &Source) -> Option<NotDrawn> {
        match self.0.images.lock().get(source) {
            Some(Linked::NotDrawn(why)) => Some(why.clone()),
            _ => None,
        }
    }

    /// `None` while it loads, if it can't be played, or if it isn't a video.
    pub(super) fn player(&self, uri: &str, kept: &[LinkedImage]) -> Option<Entity<VideoPlayer>> {
        match self.0.images.lock().get(&self.0.reads.source(uri, kept)?) {
            Some(Linked::Video(player, _)) => Some(player.clone()),
            _ => None,
        }
    }

    pub(crate) fn resolver(
        &self,
        waiter: W,
        kept: &[LinkedImage],
    ) -> impl Fn(&SharedUri) -> ImageSource + Send + Sync + 'static {
        let (images, kept) = (self.clone(), kept.to_vec());
        move |uri| {
            let (images, source) = (images.clone(), images.0.reads.source(uri, &kept));
            ImageSource::Custom(Arc::new(move |_: &mut Window, cx: &mut App| match &source {
                Some(source) => images.image(source, waiter, cx),
                None => Some(Err(ImageCacheError::Asset("not an image that's drawn".into()))),
            }))
        }
    }

    /// An error if it can't be shown, or `None` while it loads, which it starts doing the first time it's asked for.
    pub(super) fn image(
        &self,
        source: &Source,
        waiter: W,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let mut images = self.0.images.lock();
        match images.get_mut(source) {
            Some(Linked::Ready(picture) | Linked::Video(_, picture)) => return Some(Ok(picture.image.drawn().clone())),
            Some(Linked::Unreadable | Linked::NotDrawn(_)) => {
                return Some(Err(ImageCacheError::Asset("it can't be shown".into())));
            }
            Some(Linked::Loading(waiting)) => {
                if !waiting.contains(&waiter) {
                    waiting.push(waiter);
                }
                return None;
            }
            None => {}
        }
        images.insert(source.clone(), Linked::Loading(vec![waiter]));
        drop(images);
        self.load(source.clone(), cx);
        None
    }

    pub(super) fn load(&self, source: Source, cx: &mut App) {
        let (images, hub) = (self.clone(), self.0.hub.clone());
        let round = hub.round();
        let (renderer, reading) = (cx.svg_renderer(), source.clone());
        let loading = cx.background_spawn(async move {
            let bytes = match reading {
                Source::Kept { session, id } => hub.read_attachment(&session, &id).ok(),
                Source::Video { session, id } => return video(VideoSource::Kept { hub, session, id }),
                Source::Worktree { workspace, path } => {
                    match hub.call(WorkspaceFileRead { id: workspace.clone(), path: path.clone() }).ok()? {
                        FileContents::Image { data, .. } => Some(data.into_vec()),
                        // Such as an SVG, which is sent as its text.
                        FileContents::Text { text, .. } => Some(text.into_bytes()),
                        FileContents::Video { .. } => return video(VideoSource::Worktree { hub, workspace, path }),
                        FileContents::Binary | FileContents::TooBig { .. } | FileContents::Unknown => None,
                    }
                }
                Source::Embedded(uri) => embedded(&uri),
                Source::Diagram(text, palette) => match diagrams::svg(&text, &palette) {
                    Ok(svg) => Some(svg),
                    Err(why) => return Some(Read::NotDrawn(why)),
                },
            };
            read_image(bytes?, renderer)
        });
        cx.spawn(async move |cx| {
            let read = loading.await;
            let linked = cx.update(|cx| match read {
                Some(Read::Image(picture)) => Some(Linked::Ready(picture)),
                Some(Read::NotDrawn(why)) => Some(Linked::NotDrawn(why)),
                Some(Read::Video(video, still)) => {
                    let drawn = Picture { image: Decoded::Whole(still.image.clone()), size: still.size };
                    Some(Linked::Video(cx.new(|cx| VideoPlayer::new(video, still, cx)), drawn))
                }
                // Read on a connection before the one that has caught up now, so it's asked for again as it's next
                // drawn, rather than kept as unreadable.
                None if images.0.hub.round() != round => None,
                None => Some(Linked::Unreadable),
            });
            let mut held = images.0.images.lock();
            let was = match linked {
                Some(linked) => held.insert(source, linked),
                None => held.remove(&source),
            };
            drop(held);
            // One read again takes the place of what showed, which nothing draws now.
            let replaced = was.as_ref().and_then(Linked::drawn);
            let waiting = match was {
                Some(Linked::Loading(waiting)) => waiting,
                _ => Vec::new(),
            };
            cx.update(|cx| {
                if let Some(replaced) = replaced {
                    cx.drop_image(replaced, None);
                }
                (images.0.arrived)(waiting, cx);
            });
        })
        .detach();
    }
}

fn video(video: VideoSource) -> Option<Read> {
    still(&video).map(|still| Read::Video(video, still))
}

enum Read {
    Image(Picture<Decoded>),
    Video(VideoSource, Still),
    NotDrawn(NotDrawn),
}

/// `None` if it isn't an image, or can't be read, or is a drawing that can't be made safe, as `drawings` says. It takes
/// a while, so it's for a background thread.
fn read_image(bytes: Vec<u8>, renderer: SvgRenderer) -> Option<Read> {
    let (image, size) = match MediaType::sniff(&bytes).image_kind()? {
        ImageKind::Bitmap(bitmap) => {
            let image = Arc::new(Image::from_bytes(bitmap_format(bitmap), bytes));
            // Drawn whole, one too big to draw as one picture would show nothing, so it's held as a smaller copy.
            if let Some(size) = size_of(image.bytes()).filter(|size| !image_view::fits_one_picture(*size)) {
                return Decoded::shrunk(&image).map(|image| Read::Image(Picture { image, size }));
            }
            let image = image.to_image_data(renderer).ok()?;
            let size = pixels(&image)?;
            (image, size)
        }
        // At the size it says, since GPUI keeps that to itself: it draws one at twice that, and smaller when it's very
        // large.
        ImageKind::Svg => {
            let safe = drawings::safe(&bytes)?;
            (Image::from_bytes(ImageFormat::Svg, safe.svg).to_image_data(renderer).ok()?, safe.size)
        }
    };
    Some(Read::Image(Picture { image: Decoded::Whole(image), size }))
}

/// `None` for one with none, which has no shape to draw it at.
fn pixels(image: &RenderImage) -> Option<PixelSize> {
    let pixels = image.size(0);
    let side = |pixels: i32| u32::try_from(pixels).ok().filter(|side| *side > 0);
    Some(PixelSize::new(side(pixels.width.0)?, side(pixels.height.0)?))
}
