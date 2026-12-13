//! One recording at a time, here or in one of the app's fields, since there's one microphone.

use std::time::Duration;

use gpui_kit::{App, Global, Task};

use super::held::{Asks, Hold, Key, RIGHT_COMMAND_DICTATES_AFTER};
use super::inserting::PutBack;
use super::other_apps::OtherApps;
use super::placing::Rect;
use super::strip::{self, Floating, Strip};
use crate::dictating::{self, Dictating, Heard};
use crate::source::{self, Recorded};
use crate::{About, Place};

/// How long the clipboard keeps what was pasted before what it held is put back: long enough for a busy app to have
/// read it, since one that reads it after would paste what was there before.
const PUT_BACK_AFTER: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Elsewhere {
    hold: Hold,
    watching: Option<Task<()>>,
    underway: Option<Underway>,
    putting_back: Option<(PutBack, Task<()>)>,
    /// How many times it has begun dictating, which says which time a strip opened for.
    begun: u64,
}

impl Global for Elsewhere {}

enum Underway {
    /// Listening while it isn't yet known that this isn't a shortcut, so nothing is quieted or kept yet.
    Listening {
        /// Boxed, as what dictates is, since the two differ so in size, and one is under way at a time.
        recorded: Box<Recorded>,
        field: Option<Rect>,
        _timing: Task<()>,
    },
    Dictating(Box<Said>),
}

struct Said {
    dictating: Dictating,
    finals: Vec<String>,
    let_go: bool,
    /// Which of [`Elsewhere::begun`] this is.
    begun: u64,
    strip: Option<Floating>,
    _hearing: Task<()>,
}

impl Said {
    fn words(&self) -> String {
        let live = (!self.dictating.live.is_empty()).then_some(self.dictating.live.as_str());
        self.finals.iter().map(String::as_str).chain(live).collect::<Vec<_>>().join(" ")
    }
}

fn take(cx: &mut App) -> Option<Underway> {
    cx.try_global::<Elsewhere>()?;
    let mut underway = cx.global_mut::<Elsewhere>().underway.take()?;
    if let Underway::Dictating(said) = &mut underway
        && let Some(strip) = said.strip.take()
    {
        strip.close(cx);
    }
    Some(underway)
}

/// Turned on, it hears keys from then on, if the system will tell of them, and it can be turned on again once the
/// system will.
pub fn dictate_elsewhere(on: bool, cx: &mut App) {
    let elsewhere = cx.default_global::<Elsewhere>();
    if !on {
        elsewhere.watching = None;
        elsewhere.hold = Hold::Up;
        end(cx);
        return;
    }
    if elsewhere.watching.is_some() {
        return;
    }
    let Some(keys) = (OtherApps::of(cx).watch)(cx) else { return };
    let watching = cx.spawn(async move |cx| {
        while let Ok(key) = keys.recv_async().await {
            cx.update(|cx| pressed(key, cx));
        }
    });
    cx.default_global::<Elsewhere>().watching = Some(watching);
}

/// Drops what was said, as when dictation is turned off or one of the app's fields starts to dictate.
pub(crate) fn end(cx: &mut App) {
    take(cx);
}

fn pressed(key: Key, cx: &mut App) {
    match cx.default_global::<Elsewhere>().hold.pressed(key) {
        Some(Asks::Listen) => listen(cx),
        Some(Asks::Insert) => let_go(cx),
        Some(Asks::Cancel) => cancel(cx),
        None => {}
    }
}

fn listen(cx: &mut App) {
    if cx.global::<Elsewhere>().underway.is_some() || !source::ready(cx) {
        return;
    }
    let Some(target) = (OtherApps::of(cx).target)(cx) else { return };
    if dictating::may_start(Place::OtherApp, strip::AT, cx).is_err() {
        return;
    }
    let Some(recorded) = source::record(About { app: target.app, ..About::default() }, cx) else { return };
    let timing = cx.spawn(async move |cx| {
        cx.background_executor().timer(RIGHT_COMMAND_DICTATES_AFTER).await;
        cx.update(begin);
    });
    let field = target.field;
    cx.global_mut::<Elsewhere>().underway =
        Some(Underway::Listening { recorded: Box::new(recorded), field, _timing: timing });
}

/// Ends what one of the app's fields was dictating, which a shortcut leaves alone. The engine hears one recording at
/// a time, so this one is heard once that one is done.
fn begin(cx: &mut App) {
    let Some(Underway::Listening { recorded, field, .. }) = take(cx) else { return };
    source::end_fields(cx);
    let (dictating, updates) = Dictating::begin(*recorded, Place::OtherApp, cx);
    let begun = cx.global::<Elsewhere>().begun + 1;
    if let Some(opening) = strip::open(field, dictating.recording.levels(), cx) {
        cx.spawn(async move |cx| {
            if let Some(strip) = opening.await {
                cx.update(|cx| strip_opened(begun, strip, cx));
            }
        })
        .detach();
    }
    let hearing = cx.spawn(async move |cx| {
        while let Ok(update) = updates.recv_async().await {
            cx.update(|cx| heard(update, &updates, cx));
        }
        cx.update(ended);
    });
    let said = Said { dictating, finals: Vec::new(), let_go: false, begun, strip: None, _hearing: hearing };
    let elsewhere = cx.global_mut::<Elsewhere>();
    elsewhere.begun = begun;
    elsewhere.underway = Some(Underway::Dictating(Box::new(said)));
}

/// Shows what's been said so far on a strip whose window opened after it began, or closes it if it's said already.
fn strip_opened(begun: u64, strip: Floating, cx: &mut App) {
    let said = match cx.global_mut::<Elsewhere>().underway.as_mut() {
        Some(Underway::Dictating(said)) if said.begun == begun => said,
        Some(_) | None => return strip.close(cx),
    };
    let (words, let_go, view) = (said.words(), said.let_go, strip.strip());
    said.strip = Some(strip);
    view.update(cx, |view, cx| view.show(words, cx));
    if let_go {
        view.update(cx, Strip::settle);
    }
}

fn heard(update: dictation::Update, more: &flume::Receiver<dictation::Update>, cx: &mut App) {
    let Some(Underway::Dictating(said)) = cx.global_mut::<Elsewhere>().underway.as_mut() else { return };
    match said.dictating.heard(update, more, strip::AT) {
        Some(Heard::Final(text)) => said.finals.push(text),
        // Said to the log as it's heard, and there's nowhere else to say it.
        Some(Heard::Nothing | Heard::Failed(_)) | None => {}
    }
    if let Some(strip) = said.strip.as_ref().map(Floating::strip) {
        let words = said.words();
        strip.update(cx, |strip, cx| strip.show(words, cx));
    }
}

/// Let go of before it dictated, it was a tap, and what was heard is dropped. Otherwise what was said goes in once the
/// last of it is final.
fn let_go(cx: &mut App) {
    match cx.global_mut::<Elsewhere>().underway.as_mut() {
        Some(Underway::Dictating(said)) => {
            said.let_go = true;
            said.dictating.stop();
            if let Some(strip) = said.strip.as_ref().map(Floating::strip) {
                strip.update(cx, Strip::settle);
            }
        }
        Some(Underway::Listening { .. }) => drop(take(cx)),
        None => {}
    }
}

/// What an earlier hold said, still waiting for its last words after it was let go of, goes in as it would have.
fn cancel(cx: &mut App) {
    if let Some(Some(Underway::Dictating(said))) = cx.try_global::<Elsewhere>().map(|elsewhere| &elsewhere.underway)
        && said.let_go
    {
        return;
    }
    if let Some(Underway::Dictating(mut said)) = take(cx) {
        said.dictating.cancelled();
    }
}

/// Puts what was said into the field that has focus now, if the key was let go of.
fn ended(cx: &mut App) {
    let Some(Underway::Dictating(said)) = take(cx) else { return };
    let text = said.finals.join(" ");
    if !said.let_go || text.is_empty() {
        return;
    }
    let apps = OtherApps::of(cx);
    match (apps.insert)(&text, cx) {
        Ok((by, put_back)) => {
            said.dictating.inserted(&text, by);
            if let Some(put_back) = put_back {
                put_back_later(put_back, apps, cx);
            }
        }
        Err(why) => tracing::warn!(name: "dictation.not_inserted", ?why, "Couldn't put what was said into another app"),
    }
}

/// Puts back what the clipboard held a moment after a paste. Pasted again before then, with the clipboard as the
/// earlier paste left it, what this paste saved is the earlier one's text, so what the earlier one saved goes back
/// instead, once, after this one. Had the person copied something in between, that's what this one saved, and it
/// goes back rather than what they copied before.
fn put_back_later(put_back: PutBack, apps: OtherApps, cx: &mut App) {
    let earlier = cx.global_mut::<Elsewhere>().putting_back.take();
    let put_back = match earlier {
        Some((earlier, _waiting)) if earlier.ours == put_back.saved_at => PutBack { held: earlier.held, ..put_back },
        _ => put_back,
    };
    let waiting = cx.spawn(async move |cx| {
        cx.background_executor().timer(PUT_BACK_AFTER).await;
        cx.update(|cx| {
            if let Some((put_back, _this)) = cx.global_mut::<Elsewhere>().putting_back.take() {
                (apps.put_back)(put_back, cx);
            }
        });
    });
    cx.global_mut::<Elsewhere>().putting_back = Some((put_back, waiting));
}

#[cfg(any(test, feature = "testing"))]
pub(crate) fn recording(cx: &App) -> Option<&dictation::Recording> {
    match cx.try_global::<Elsewhere>()?.underway.as_ref()? {
        Underway::Listening { recorded, .. } => Some(&recorded.listening.recording),
        Underway::Dictating(said) => Some(&said.dictating.recording),
    }
}
