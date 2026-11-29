//! The keys pressed in other apps, the app in front and its field, by the system's word. The app as it runs goes by
//! the system's, and a test says itself what the system would, and sees what went in.

#[cfg(any(test, feature = "testing"))]
use gpui_kit::WindowId;
use gpui_kit::{App, Global, Window};

use super::held::Key;
#[cfg(any(test, feature = "testing"))]
use super::inserting::{Changes, Held};
use super::inserting::{Insertion, NotInserted, PutBack};
use super::placing::{Display, Rect};
use super::system;
#[cfg(any(test, feature = "testing"))]
use crate::InsertedBy;

/// Whether this platform can dictate into other apps, as only a Mac can, so elsewhere Settings doesn't offer it.
pub const REACHES_OTHER_APPS: bool = cfg!(target_os = "macos");

/// The app whose field has focus, which holding the key dictates into.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    /// Its name, if the system says.
    pub(crate) app: Option<String>,
    /// Where its field is, if the system says.
    pub(crate) field: Option<Rect>,
}

/// What says what other apps are doing, and puts text into them.
#[derive(Clone, Copy)]
pub(crate) struct OtherApps {
    /// Starts hearing keys pressed anywhere, until the receiver is dropped, or `None` where the system won't tell of
    /// them, as a Mac won't to an app not let monitor input.
    pub(crate) watch: fn(&mut App) -> Option<flume::Receiver<Key>>,
    /// The app in front, unless it's this one or its field is for a password.
    pub(crate) target: fn(&App) -> Option<Target>,
    /// Each display, the main one first, which the strip floats on.
    pub(crate) displays: fn(&App) -> Vec<Display>,
    /// Has the strip's window let every click through to what's under it, so a click never makes it the key window,
    /// and stay while the app is hidden.
    pub(crate) float_apart: fn(&Window, &mut App),
    pub(crate) insert: fn(&str, &mut App) -> Insertion,
    pub(crate) put_back: fn(PutBack, &mut App),
}

impl Global for OtherApps {}

impl OtherApps {
    /// None, which hears no key and reaches no app.
    const NONE: Self = Self {
        watch: |_| None,
        target: |_| None,
        displays: |_| Vec::new(),
        float_apart: |_, _| {},
        insert: |_, _| Err(NotInserted::NotHere),
        put_back: |_, _| {},
    };

    /// The one the app was given.
    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::NONE)
    }
}

/// Has dictating into other apps go by the system, as the app does as it runs. Without this, no key is heard outside
/// the app.
pub fn watch_other_apps(cx: &mut App) {
    cx.set_global(OtherApps {
        watch: |_| system::watch(),
        target: |_| system::target(),
        displays: |_| system::displays(),
        float_apart: |window, _| system::float_apart(window),
        insert: |text, _| system::insert(text),
        put_back: |put_back, _| system::put_back(put_back),
    });
}

/// What a test has the system say of other apps, and what went into them.
#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct Faked {
    keys: Option<flume::Sender<Key>>,
    target: Option<Target>,
    /// Whether what's said is pasted, as where Accessibility can't put it in, rather than put in through it.
    pastes: bool,
    inserted: Vec<String>,
    /// The text on the clipboard.
    clipboard: String,
    /// How many times something has been put on the clipboard, as a Mac counts its changes.
    changes: isize,
    /// How many times what the clipboard held has been put back.
    put_back: usize,
    /// The windows made to let every click through, and stay while the app is hidden.
    floating_apart: Vec<WindowId>,
}

#[cfg(any(test, feature = "testing"))]
impl Global for Faked {}

/// What the person has copied, as a test starts.
#[cfg(any(test, feature = "testing"))]
pub const COPIED_ELSEWHERE: &str = "What was copied";

/// `text`, as the clipboard holds it.
#[cfg(any(test, feature = "testing"))]
fn holding(text: &str) -> Held {
    Held { items: vec![vec![("public.utf8-plain-text".to_string(), text.as_bytes().to_vec())]] }
}

/// The text `held` holds.
#[cfg(any(test, feature = "testing"))]
fn text_of(held: &Held) -> String {
    let text = held.items.first().and_then(|item| item.first());
    text.map_or_else(String::new, |(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
}

/// What the test has the system say, which dictating into other apps goes by from the first time this is called. No
/// other app is in front until the test says one is.
#[cfg(any(test, feature = "testing"))]
fn faked(cx: &mut App) -> &mut Faked {
    if !cx.has_global::<Faked>() {
        cx.set_global(Faked { clipboard: COPIED_ELSEWHERE.to_string(), ..Faked::default() });
        cx.set_global(OtherApps {
            watch: |cx| {
                let (keys, heard) = flume::unbounded();
                faked(cx).keys = Some(keys);
                Some(heard)
            },
            target: |cx| cx.try_global::<Faked>().and_then(|faked| faked.target.clone()),
            displays: |_| vec![Display { id: 1, bounds: Rect { x: 0., y: 0., width: 1440., height: 900. } }],
            float_apart: |window, cx| faked(cx).floating_apart.push(window.window_handle().window_id()),
            insert: |text, cx| {
                let faked = faked(cx);
                faked.inserted.push(text.to_string());
                if !faked.pastes {
                    return Ok((InsertedBy::Accessibility, None));
                }
                let saved_at = Changes(faked.changes);
                let held = holding(&std::mem::replace(&mut faked.clipboard, text.to_string()));
                faked.changes += 1;
                Ok((InsertedBy::Pasting, Some(PutBack { held, saved_at, ours: Changes(faked.changes) })))
            },
            put_back: |put_back, cx| {
                let faked = faked(cx);
                faked.clipboard = text_of(&put_back.held);
                faked.put_back += 1;
            },
        });
    }
    cx.global_mut::<Faked>()
}

/// Has the system say `app` is in front, with a field that isn't for a password, or, with `None`, that this app is,
/// or a password field has focus.
#[cfg(any(test, feature = "testing"))]
pub fn focus_another_app(app: Option<&str>, cx: &mut App) {
    let field = Some(Rect { x: 200., y: 300., width: 480., height: 28. });
    faked(cx).target = app.map(|app| Target { app: Some(app.to_string()), field });
}

/// Presses the right Command key, alone, in whichever app is in front, or lets go of it.
#[cfg(any(test, feature = "testing"))]
pub fn hold_right_command(down: bool, cx: &mut App) {
    press(if down { Key::RightCommandDown { alone: true } } else { Key::RightCommandUp }, cx);
}

/// Presses another key, as a shortcut would with the right Command key held.
#[cfg(any(test, feature = "testing"))]
pub fn press_another_key(cx: &mut App) {
    press(Key::Other, cx);
}

#[cfg(any(test, feature = "testing"))]
fn press(key: Key, cx: &mut App) {
    if let Some(keys) = &faked(cx).keys {
        let _ = keys.send(key);
    }
}

/// Whether keys pressed in other apps are being heard.
#[cfg(any(test, feature = "testing"))]
pub fn watching_other_apps(cx: &mut App) -> bool {
    faked(cx).keys.as_ref().is_some_and(|keys| !keys.is_disconnected())
}

/// What went into other apps' fields, in order.
#[cfg(any(test, feature = "testing"))]
pub fn inserted_elsewhere(cx: &mut App) -> Vec<String> {
    faked(cx).inserted.clone()
}

/// Has what's said in other apps be pasted, as where Accessibility can't put it in.
#[cfg(any(test, feature = "testing"))]
pub fn paste_into_other_apps(cx: &mut App) {
    faked(cx).pastes = true;
}

/// Copies `text`, as the person does in another app.
#[cfg(any(test, feature = "testing"))]
pub fn copy_elsewhere(text: &str, cx: &mut App) {
    let faked = faked(cx);
    faked.clipboard = text.to_string();
    faked.changes += 1;
}

/// How many times what the clipboard held has been put back after a paste.
#[cfg(any(test, feature = "testing"))]
pub fn clipboard_put_back(cx: &mut App) -> usize {
    faked(cx).put_back
}

/// The text on the clipboard other apps paste from, which starts as [`COPIED_ELSEWHERE`].
#[cfg(any(test, feature = "testing"))]
pub fn clipboard_elsewhere(cx: &mut App) -> String {
    faked(cx).clipboard.clone()
}

/// Whether the window `window` was made to let every click through to what's under it, and stay while the app is
/// hidden.
#[cfg(any(test, feature = "testing"))]
pub fn floats_apart(window: WindowId, cx: &mut App) -> bool {
    faked(cx).floating_apart.contains(&window)
}
