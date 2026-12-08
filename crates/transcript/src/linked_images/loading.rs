use super::{drawings, drawn};
use crate::attachments::{bitmap_format, size_of};
use crate::diagrams::{self, NotDrawn, Palette};
use crate::images_that_open::{Decoded, Picture};
use crate::transcript::Transcript;
use crate::videos::{Still, VideoPlayer, VideoSource, still};
use client_core::{Hub, Round};
use gpui_kit::component::text::MarkdownExtensions;
use gpui_kit::{
    App, AppContext as _, Entity, Image, ImageCacheError, ImageFormat, ImageSource, RenderImage, SharedUri,
    SvgRenderer, WeakEntity, Window,
};
use image_view::PixelSize;
use parking_lot::Mutex;
use protocol::attachment::{AttachmentBytes, ImageKind, MediaType};
use protocol::event::LinkedImage;
use protocol::model::{AttachmentId, Seq, SessionId};
use std::collections::HashMap;
use std::sync::Arc;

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
    pub(super) session: SessionId,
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Source {
    /// The copy the hub kept when the text came.
    Kept(AttachmentId),
    /// Read a part at a time as it plays, rather than whole.
    Video(AttachmentId),
    Embedded(String),
    Diagram(Arc<str>, Palette),
}

impl LinkedImages<Seq> {
    /// Each of whose rows is measured again when one it waited for comes.
    pub(crate) fn of_transcript(hub: Hub, session: SessionId, transcript: WeakEntity<Transcript>) -> Self {
        Self::new(hub, session, move |waiting, cx| {
            let _ = transcript.update(cx, |transcript, cx| {
                for seq in waiting {
                    transcript.remeasure(seq, cx);
                }
            });
        })
    }
}

impl<W: Waiter> LinkedImages<W> {
    pub(crate) fn new(
        hub: Hub,
        session: SessionId,
        arrived: impl Fn(Vec<W>, &mut App) + Send + Sync + 'static,
    ) -> Self {
        let (images, round) = (Mutex::new(HashMap::new()), Mutex::new(hub.round()));
        Self(Arc::new(Shared { session, hub, round, images, arrived: Box::new(arrived) }))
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
        self.drawn(&source(uri, kept)?, waiter, cx)?.ok()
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
        match self.0.images.lock().get(&source(uri, kept)?) {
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
            let (images, source) = (images.clone(), source(uri, &kept));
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
        let (images, hub, session) = (self.clone(), self.0.hub.clone(), self.0.session.clone());
        let round = hub.round();
        let (renderer, reading) = (cx.svg_renderer(), source.clone());
        let loading = cx.background_spawn(async move {
            let bytes = match reading {
                Source::Kept(id) => hub.read_attachment(&session, &id).ok(),
                Source::Video(id) => {
                    let video = VideoSource::Kept { hub, session, id };
                    return still(&video).map(|still| Read::Video(video, still));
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
            let waiting = match was {
                Some(Linked::Loading(waiting)) => waiting,
                _ => Vec::new(),
            };
            cx.update(|cx| (images.0.arrived)(waiting, cx));
        })
        .detach();
    }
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

/// `None` if it isn't drawn: on the web, elsewhere on the machine, in the workspace without a copy the hub kept, or a
/// copy of a kind this build doesn't know.
fn source(uri: &str, kept: &[LinkedImage]) -> Option<Source> {
    if uri.starts_with("data:") {
        return Some(Source::Embedded(uri.to_string()));
    }
    let image = kept.iter().find(|image| image.address == uri)?;
    let (id, media_type) = (image.attachment.id.clone(), image.attachment.media_type);
    if media_type.is_video() { Some(Source::Video(id)) } else { media_type.is_image().then_some(Source::Kept(id)) }
}

/// If it's written as base64, as an image has to be.
fn embedded(uri: &str) -> Option<Vec<u8>> {
    let (meta, base64) = uri.strip_prefix("data:")?.split_once(',')?;
    meta.ends_with(";base64").then(|| AttachmentBytes::from_base64(base64)).flatten().map(AttachmentBytes::into_vec)
}

#[cfg(test)]
mod tests {
    use protocol::attachment::{Attachment, MediaType};
    use protocol::event::LinkedImage;
    use protocol::model::AttachmentId;

    use super::{Source, embedded, source};

    #[test]
    fn an_image_in_the_workspace_is_the_copy_its_text_names_by_the_address_it_gives() {
        let attachment = Attachment {
            id: AttachmentId::from("a1".to_string()),
            name: "shot.png".into(),
            media_type: MediaType::Png,
            size_bytes: 3,
        };
        let kept = [LinkedImage { address: "docs/a%20shot.png".into(), attachment }];

        assert_eq!(source("docs/a%20shot.png", &kept), Some(Source::Kept(AttachmentId::from("a1".to_string()))));
        assert_eq!(source("docs/a shot.png", &kept), None, "only by the address as the text gives it");
        assert_eq!(source("docs/other.png", &kept), None, "one with no copy isn't drawn");
    }

    /// A copy of a kind this build doesn't know isn't read, since a newer hub may keep something big, such as a video
    /// it has a new kind for.
    #[test]
    fn a_copy_of_a_kind_this_build_doesn_t_know_isn_t_read() {
        let attachment = Attachment {
            id: AttachmentId::from("a1".to_string()),
            name: "clip.mkv".into(),
            media_type: MediaType::Unknown,
            size_bytes: 3,
        };
        let kept = [LinkedImage { address: "clip.mkv".into(), attachment }];

        assert_eq!(source("clip.mkv", &kept), None);
    }

    #[test]
    fn an_image_written_into_the_text_is_its_own_bytes_and_one_on_the_web_isnt_drawn() {
        assert_eq!(embedded("data:image/png;base64,R0lGODlh"), Some(b"GIF89a".to_vec()));
        assert_eq!(embedded("data:image/svg+xml,<svg/>"), None);
        assert_eq!(source("https://example.com/shot.png", &[]), None);
        assert_eq!(source("", &[]), None);
    }
}
