use std::rc::Rc;
use std::sync::Arc;

use client_core::ClientError;
use difference::Difference;
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Subscription, SvgRenderer, Task};
use protocol::client::files::{WorkspaceFileRead, WorkspaceFileReadAt};
use protocol::model::{CommitId, FileContents};

use super::{difference, has_pictures};
use crate::file_image::FileImage;
use crate::file_view::{Read, Unshown, hash, is_drawing, what_it_gives};
use crate::review::{Review, ReviewEvent};
use crate::shared_choice::{Chosen, chosen};

/// The file diff has it only while it shows images.
pub const KEY_CONTEXT: &str = "ImageDiff";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Comparison {
    #[default]
    SideBySide,
    /// One side at a time, in one place, so what changed jumps out as it flips. It's chosen as Before or After.
    Flip,
    Difference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    Before,
    #[default]
    After,
}

#[derive(Clone, Copy)]
pub(super) enum Outcome<'a> {
    Comparing,
    /// Either couldn't be decoded.
    Failed,
    Made(&'a Rc<Difference>),
}

pub(super) struct Compared {
    /// The hashes of the two images' bytes, before and after.
    pub(super) of: (u64, u64),
    /// `None` when they couldn't be compared.
    pub(super) difference: Option<Rc<Difference>>,
}

/// Every workspace shares it until the app quits, as the layout of the changes is.
pub fn comparison(cx: &App) -> Comparison {
    chosen(cx)
}

#[derive(Clone)]
pub(super) enum Side {
    Loading,
    /// The side before, for a file the change adds, or after, for one it removes.
    Absent,
    Image(FileImage),
    /// It can't be drawn, and this says why.
    Other(SharedString),
}

impl Side {
    pub(super) fn hash(&self) -> Option<u64> {
        let Side::Image(image) = self else { return None };
        Some(image.hash)
    }

    pub(super) fn set(&mut self, next: Side, cx: &mut App) {
        if let Side::Image(image) = std::mem::replace(self, next) {
            image.release(cx);
        }
    }
}

pub struct ImageDiff {
    pub(super) review: Entity<Review>,
    pub(super) path: Option<SharedString>,
    pub(super) before: Side,
    pub(super) after: Side,
    /// What a commit holds can't change, so the image before isn't read again while these are the same.
    pub(super) before_from: Option<(CommitId, String)>,
    /// How many times the sides have been read, so only the newest answer is shown.
    pub(super) reads: u64,
    pub(super) shown: Shown,
    pub(super) compared: Option<Compared>,
    pub(super) comparing: Option<((u64, u64), Task<()>)>,
    pub(super) _subscriptions: [Subscription; 3],
}

impl ImageDiff {
    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        // The diff is loaded again when what it changes may have, mostly as a turn ends.
        let loading = cx.subscribe(&review, |t, _, event: &ReviewEvent, cx| {
            if matches!(event, ReviewEvent::Loaded) {
                t.read(cx);
            }
        });
        // Comparing waits until it's drawn, so a workspace that isn't shown doesn't.
        let choosing = cx.observe_global::<Chosen<Comparison>>(|t, cx| {
            if comparison(cx) != Comparison::Difference {
                t.comparing = None;
            }
            cx.notify();
        });
        let releasing = cx.on_release(|t, cx| {
            t.forget_difference(cx);
            t.before.set(Side::Absent, cx);
            t.after.set(Side::Absent, cx);
        });
        let (before, after, shown) = (Side::Loading, Side::Loading, Shown::default());
        let subscriptions = [loading, choosing, releasing];
        Self {
            review,
            path: None,
            before,
            after,
            before_from: None,
            reads: 0,
            shown,
            compared: None,
            comparing: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows the images of the file at `path`. Only a file the diff says isn't text, or an SVG, is read.
    pub fn show(&mut self, path: Option<SharedString>, cx: &mut Context<Self>) {
        if self.path == path {
            return;
        }
        self.path = path;
        // So what's being read of the file before is dropped when it comes.
        self.reads += 1;
        self.before.set(Side::Loading, cx);
        self.after.set(Side::Loading, cx);
        (self.before_from, self.shown) = (None, Shown::default());
        self.forget_difference(cx);
        self.read(cx);
        cx.notify();
    }

    pub(super) fn images(&self) -> Option<(&FileImage, &FileImage)> {
        let (Side::Image(before), Side::Image(after)) = (&self.before, &self.after) else { return None };
        Some((before, after))
    }

    pub fn flip(&mut self, cx: &mut Context<Self>) {
        let next = match self.shown {
            Shown::Before => Shown::After,
            Shown::After => Shown::Before,
        };
        self.show_side(next, cx);
    }

    pub(super) fn show_side(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if self.images().is_some() && comparison(cx) == Comparison::Flip {
            self.shown = shown;
            cx.notify();
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn shown(&self) -> Shown {
        self.shown
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn said_in_strip(&self, cx: &App) -> Vec<String> {
        let Some(told) = self.told_now(cx) else { return Vec::new() };
        let sides = told.sides.into_iter().map(|(name, about)| match about {
            Some(about) => format!("{name} {about}"),
            None => name.to_string(),
        });
        sides.chain(told.changed).collect()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn difference(&self) -> Option<String> {
        let compared = self.compared.as_ref()?;
        Some(compared.difference.as_ref().map_or_default(|difference| difference.describe()))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn pictures(&self) -> Vec<std::sync::Arc<gpui_kit::RenderImage>> {
        let sides = [&self.before, &self.after].into_iter().flat_map(|side| match side {
            Side::Image(image) => image.pictures(),
            Side::Loading | Side::Absent | Side::Other(_) => Vec::new(),
        });
        let changed = self.compared.as_ref().and_then(|compared| compared.difference.as_ref());
        sides.chain(changed.into_iter().flat_map(|difference| difference.picture.pictures())).collect()
    }

    pub(super) fn difference_shown(&self) -> Outcome<'_> {
        let Some((before, after)) = self.images() else { return Outcome::Comparing };
        let compared = self.compared.as_ref().filter(|compared| compared.of == (before.hash, after.hash));
        match compared.map(|compared| compared.difference.as_ref()) {
            None => Outcome::Comparing,
            Some(None) => Outcome::Failed,
            Some(Some(difference)) => Outcome::Made(difference),
        }
    }

    /// Comparing two others in their place stops it.
    pub(super) fn compare_if_wanted(&mut self, cx: &mut Context<Self>) {
        let Some((before, after)) = self.images() else { return };
        let pair = (before.hash, after.hash);
        let made = self.compared.as_ref().is_some_and(|compared| compared.of == pair);
        let comparing = self.comparing.as_ref().is_some_and(|(of, _)| *of == pair);
        if comparison(cx) != Comparison::Difference || made || comparing {
            return;
        }
        let (before, after, colour) = (before.clone(), after.clone(), difference::colour(look::colors(cx).modified));
        let task = cx.spawn(async move |this, cx| {
            // Dropping the task can't interrupt a synchronous render. The worker checks between tiles.
            let active = Arc::new(());
            let wanted = Arc::downgrade(&active);
            let difference = cx
                .background_spawn(
                    async move { Difference::between(&before, &after, colour, || wanted.strong_count() > 0) },
                )
                .await;
            drop(active);
            let _ = this.update(cx, |t, cx| {
                t.forget_difference(cx);
                t.compared = Some(Compared { of: pair, difference: difference.map(Rc::new) });
                cx.notify();
            });
        });
        self.comparing = Some((pair, task));
    }

    pub(super) fn forget_difference(&mut self, cx: &mut App) {
        self.comparing = None;
        if let Some(difference) = self.compared.take().and_then(|compared| compared.difference) {
            difference.picture.release(cx);
        }
    }

    /// What each side shows, before and after: an image's kind and size, `none` for a side the change hasn't got,
    /// `loading`, or why it can't be drawn.
    #[cfg(any(test, feature = "testing"))]
    pub fn described(&self) -> (String, String) {
        let describe = |side: &Side| match side {
            Side::Loading => "loading".to_string(),
            Side::Absent => "none".to_string(),
            Side::Image(image) => image.describe(),
            Side::Other(why) => why.to_string(),
        };
        (describe(&self.before), describe(&self.after))
    }

    /// Keeping what's shown until they're read, and what's shown of one that hasn't changed.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.as_ref() else { return };
        let review = self.review.read(cx);
        let images = review.file_against().filter(|(file, _)| has_pictures(file) && file.path() == path);
        let Some((file, base)) = images else { return };
        let drawn_with = is_drawing(path).then(|| cx.svg_renderer());
        let (before, after) = (file.old_path().map(ToString::to_string), file.new_path().map(ToString::to_string));
        let ((hub, id), base) = (review.source(), base.clone());
        let from = before.clone().map(|before| (base.clone(), before));
        let read_before = from.is_none() || from != self.before_from || !matches!(self.before, Side::Image(_));
        let shown = (self.before.hash(), self.after.hash());
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let sides = cx.background_spawn(async move {
                let side = |contents, shown| side(contents, shown, drawn_with.clone());
                let before = match before {
                    _ if !read_before => None,
                    None => Some(Side::Absent),
                    Some(path) => side(hub.call(WorkspaceFileReadAt { id: id.clone(), commit: base, path }), shown.0),
                };
                let after = after.map_or(Some(Side::Absent), |path| {
                    side(
                        hub.call(WorkspaceFileRead { id, path: protocol::model::FilePath::Worktree(path) })
                            .map(|file| file.contents),
                        shown.1,
                    )
                });
                (before, after)
            });
            let (before, after) = sides.await;
            let _ = this.update(cx, |t, cx| {
                if read != t.reads {
                    return;
                }
                if let Some(before) = before {
                    t.before_from = from.filter(|_| matches!(before, Side::Image(_)));
                    t.before.set(before, cx);
                }
                if let Some(after) = after {
                    t.after.set(after, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Decodes an image, or draws an SVG, which the worker sends as text, with `drawn_with`, which only an SVG's diff has.
/// `None` when what's shown stays: when the read was lost with the connection, and the side is read again with the diff
/// on the next one, or when it's `shown`, the hash of the image shown, read again.
pub(super) fn side(
    contents: Result<FileContents, ClientError>,
    shown: Option<u64>,
    drawn_with: Option<SvgRenderer>,
) -> Option<Side> {
    let read = |data: &[u8], image: &dyn Fn(u64) -> Option<FileImage>| {
        let hash = hash(data);
        let image = (shown != Some(hash)).then(|| image(hash))?;
        Some(image.map_or_else(|| Side::Other(Unshown::Unreadable.said().into()), Side::Image))
    };
    let why = match what_it_gives(contents) {
        Read::Lost(_) => return None,
        Read::Image(media_type, data) => return read(&data, &|hash| FileImage::read(media_type, &data, hash)),
        Read::Text(text) if text.is_empty() => Unshown::Empty,
        Read::Text(text) => match drawn_with {
            Some(renderer) => {
                return read(text.as_bytes(), &|hash| FileImage::drawn(text.as_bytes(), hash, renderer.clone()));
            }
            None => Unshown::Text,
        },
        Read::Video(..) => Unshown::Video,
        Read::Instead(why) => why,
    };
    Some(Side::Other(why.said().into()))
}
