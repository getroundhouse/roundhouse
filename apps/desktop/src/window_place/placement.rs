use std::path::Path;
use std::time::Duration;

use client_core::this_device::{Saver, read_json, write_json};
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, DisplayId, Global, Pixels, Size, Task, Window, WindowBounds, point, px, size,
};
use serde::{Deserialize, Serialize};

use super::system;

pub(super) const FILE: &str = "window.json";

/// Dragging the window moves it on every frame, and only where it ends up is worth writing.
pub(crate) const SETTLES_AFTER: Duration = Duration::from_millis(500);

/// The window's size, in the middle of the main display, until it has been left somewhere.
const USUAL_SIZE: (f32, f32) = (1320.0, 860.0);

/// The height of the strip along the window's top, which it's moved by, so it has to be on its display for the window
/// to open where it was.
const WITHIN_REACH: Pixels = px(40.0);

/// One settings page with its margins, after both navigation columns have folded away.
pub(crate) const MIN_WIDTH: Pixels = px(480.0);

pub(crate) fn minimum_size() -> Size<Pixels> {
    size(MIN_WIDTH, WITHIN_REACH)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The app goes on keeping where it was and the workspace, in its data directory.
    WhereItWasLeft,
    /// It opens in its usual place, for a picture of the app. Nothing is kept.
    InItsUsualPlace,
}

/// Where the window opens: where it was left, or else its usual place. From then on [`follow`] keeps up with the
/// window, and the app waits for where it is to be saved as it quits.
pub(crate) fn open_at(opens: Opens, data_dir: &Path, cx: &mut App) -> (Option<DisplayId>, WindowBounds) {
    let left = match opens {
        Opens::WhereItWasLeft => load(data_dir, cx),
        Opens::InItsUsualPlace => None,
    };
    if let Some(Opening { display, bounds }) = left {
        return (Some(display), bounds);
    }
    let usual = size(px(USUAL_SIZE.0), px(USUAL_SIZE.1));
    (None, WindowBounds::Windowed(Bounds::centered(None, usual, cx)))
}

pub(crate) fn follow<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    if !cx.has_global::<Kept>() {
        return;
    }
    let opened_at = Place::of(window, cx);
    let kept = cx.global_mut::<Kept>();
    (kept.window, kept.opened_at) = (Some(window.window_handle()), opened_at.filter(|_| kept.in_usual_place));
    // GPUI says the bounds changed whenever the window comes to the front or leaves it, too.
    cx.observe_window_bounds(window, |_, window, cx| moved(window, cx)).detach();
}

/// Sees where the window is as it closes. By then the window is gone, so this is the last look at it. Without it, a
/// window closed after leaving full screen would count as still in it.
pub(crate) fn last_look(window: &Window, cx: &mut App) {
    if cx.has_global::<Kept>() {
        see(window, cx);
    }
}

fn moved(window: &Window, cx: &mut App) {
    see(window, cx);
    let settling = cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLES_AFTER).await;
        cx.update(save);
    });
    cx.global_mut::<Kept>().settling = Some(settling);
}

fn see(window: &Window, cx: &mut App) {
    if let Some(place) = Place::of(window, cx) {
        cx.global_mut::<Kept>().last_seen = Some(place);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct DisplayUuid(pub(super) String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    Windowed,
    /// Where the system keeps that apart from a size someone dragged it to. A Mac doesn't, so a window that fills the
    /// screen there is `Windowed`, at that size.
    Maximized,
    FullScreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Place {
    /// `None` when the display has no ID to keep, which counts as the main display.
    pub(super) display: Option<DisplayUuid>,
    /// In GPUI's terms, in points. In any other mode than `Windowed`, where it goes back to on leaving that mode.
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) mode: Mode,
}

pub(super) struct Attached {
    pub(super) id: DisplayId,
    pub(super) uuid: Option<DisplayUuid>,
    /// In the coordinates a window's bounds on it are in.
    pub(super) bounds: Bounds<Pixels>,
    pub(super) main: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct Opening {
    pub(super) display: DisplayId,
    pub(super) bounds: WindowBounds,
}

impl Place {
    /// `None` while the window is on no display, as while it closes, and on Windows while it's minimized or destroyed,
    /// when it still goes back to where it was last seen.
    pub(super) fn of(window: &Window, cx: &App) -> Option<Self> {
        let display = window.display(cx)?;
        let (bounds, mode) = match system::window_bounds(window)? {
            WindowBounds::Windowed(bounds) => (bounds, Mode::Windowed),
            WindowBounds::Maximized(bounds) => (bounds, Mode::Maximized),
            WindowBounds::Fullscreen(bounds) => (bounds, Mode::FullScreen),
        };
        Some(Self {
            display: uuid(display.as_ref()),
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            mode,
        })
    }

    /// `None` when its display is gone, or too little of it would be on that display to reach.
    pub(super) fn opening(&self, attached: &[Attached]) -> Option<Opening> {
        let display = attached.iter().find(|display| match &self.display {
            Some(uuid) => display.uuid.as_ref() == Some(uuid),
            None => display.main,
        })?;
        // What overlaps a display is worked out with `min` and `max`, which pass over what isn't a number.
        if ![self.x, self.y, self.width, self.height].into_iter().all(f32::is_finite) {
            return None;
        }
        let mut bounds = Bounds::new(point(px(self.x), px(self.y)), size(px(self.width), px(self.height)));
        let strip = Bounds::new(bounds.origin, size(bounds.size.width, WITHIN_REACH));
        let showing = strip.intersect(&display.bounds).size;
        let within_reach =
            bounds.size.height >= WITHIN_REACH && showing.width >= WITHIN_REACH && showing.height >= WITHIN_REACH;
        bounds.size.width = bounds.size.width.max(MIN_WIDTH);
        within_reach.then_some(Opening {
            display: display.id,
            bounds: match self.mode {
                Mode::Windowed => WindowBounds::Windowed(bounds),
                Mode::Maximized => WindowBounds::Maximized(bounds),
                Mode::FullScreen => WindowBounds::Fullscreen(bounds),
            },
        })
    }

    /// A window still in its usual place isn't saved, so one that opened there because its display was gone goes back
    /// to that display once it's attached again.
    pub(super) fn is_news(&self, saved: Option<&Self>, opened_at: Option<&Self>) -> bool {
        Some(self) != saved && Some(self) != opened_at
    }
}

fn uuid(display: &dyn gpui_kit::PlatformDisplay) -> Option<DisplayUuid> {
    display.uuid().ok().map(|uuid| DisplayUuid(uuid.to_string()))
}

fn attached(cx: &App) -> Vec<Attached> {
    let main = cx.primary_display().map(|display| display.id());
    let attached = |display: &std::rc::Rc<dyn gpui_kit::PlatformDisplay>| Attached {
        id: display.id(),
        uuid: uuid(display.as_ref()),
        bounds: display.bounds(),
        main: Some(display.id()) == main,
    };
    cx.displays().iter().map(attached).collect()
}

pub(super) fn read(path: &Path) -> Option<Place> {
    read_json(path).unwrap_or_else(|error| {
        tracing::warn!(
            name: "window.place_unread",
            %error,
            "Couldn't read where the window was left, so it opens in its usual place"
        );
        None
    })
}

struct Kept {
    pub(super) saver: Saver<Place>,
    pub(super) saved: Option<Place>,
    pub(super) in_usual_place: bool,
    pub(super) opened_at: Option<Place>,
    pub(super) window: Option<AnyWindowHandle>,
    pub(super) last_seen: Option<Place>,
    /// Each move replaces it, which stops the one before.
    pub(super) settling: Option<Task<()>>,
}

impl Global for Kept {}

/// It looks at the window again rather than going by where it last moved to, because GPUI says nothing once the window
/// has finished leaving full screen. A window that has closed is where it was last seen.
fn save(cx: &mut App) {
    if let Some(window) = cx.global::<Kept>().window {
        let _ = window.update(cx, |_, window, cx| see(window, cx));
    }
    let kept = cx.global_mut::<Kept>();
    let Some(now) = kept.last_seen.clone() else { return };
    if !now.is_news(kept.saved.as_ref(), kept.opened_at.as_ref()) {
        return;
    }
    kept.opened_at = None;
    kept.saved = Some(now.clone());
    kept.saver.save(now);
}

/// The first time, it also starts what saves where the window is.
fn load(data_dir: &Path, cx: &mut App) -> Option<Opening> {
    let path = data_dir.join(FILE);
    let left = read(&path);
    let opening = left.as_ref().and_then(|place| place.opening(&attached(cx)));
    let in_usual_place = opening.is_none();
    if cx.has_global::<Kept>() {
        cx.global_mut::<Kept>().in_usual_place = in_usual_place;
        return opening;
    }
    // Nobody is told, since the only cost is the window opening somewhere else next time.
    let failed = |e| tracing::warn!(name: "window.place_unsaved", error = %e, "Couldn't save where the window is");
    let saver = Saver::start(move |place| write_json(&path, place), failed);
    let (opened_at, window, last_seen, settling) = (None, None, None, None);
    cx.set_global(Kept { saver, saved: left, in_usual_place, opened_at, window, last_seen, settling });
    // Quitting doesn't give the wait for the window to settle its turn, so this saves where it is now.
    crate::saving::saving_before_quitting(
        |cx| {
            cx.has_global::<Kept>().then(|| {
                save(cx);
                cx.global::<Kept>().saver.saved()
            })
        },
        cx,
    );
    opening
}
