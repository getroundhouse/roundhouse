//! Dictation's model is on only while the app is in front, since iOS soon suspends an app in the background, and the
//! model takes 1.4 GB of what iOS lets the app use.

use std::path::Path;
use std::sync::Arc;

use client_core::this_device::Choice;
use client_ui::dictation_model::{self, dictating};
use client_ui::dictation_status::{self, Here, STATUS, gigabytes};
use client_ui::{Action, StatusBox, Tone, recordings};
use dictation::{Load, Model, Setup};
use dictation_ui::inputs::AudioSource;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Context, Global, SharedString, Subscription, Task};

use crate::network::Network;
use crate::{background, settings};

pub(crate) const HERE: &str = "this iPhone";

pub const DOWNLOAD_ON_MOBILE_DATA: &str = "dictation-download-on-mobile-data";

struct Following {
    network: Arc<dyn Network>,
    in_front: bool,
    mobile_data: MobileData,
    waiting: bool,
    not_deleted: Option<SharedString>,
    _choice: Subscription,
    _network: Task<()>,
}

impl Global for Following {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MobileData {
    NotSaid,
    Asking,
    Download,
}

/// Call once, as the app starts.
pub fn start(data_dir: &Path, network: Arc<dyn Network>, cx: &mut App) {
    crate::recordings::start(data_dir, cx);
    let mut setup = Setup::nemotron(data_dir.join("dictation").join("model-asr-nemotron"));
    setup.load = finishing(setup.load, background::keep_running("Loading dictation's model"));
    begin(Model::new(setup), AudioSource::Microphone, network, cx);
}

/// A load keeps the app running once the person leaves, for as long as iOS allows, about half a minute, rather than
/// being suspended at once. The first load compiles the model for the Neural Engine, which takes a while, and iOS
/// keeps what it compiled, so the next is quick.
fn finishing<Running>(load: Load, keep_running: impl Fn() -> Running + Send + Sync + 'static) -> Load {
    Arc::new(move |dir| {
        let _running = keep_running();
        load(dir)
    })
}

fn begin(model: Model, audio: AudioSource, network: Arc<dyn Network>, cx: &mut App) {
    // A recording of the model held before can't go on with this one.
    dictation_ui::unavailable(cx);
    model.visibility_changed(true);
    dictation_model::hold(model, audio, HERE, cx);
    dictation_ui::install(source(), cx);
    let changed = network.changed();
    let on_another_network = cx.spawn(async move |cx: &mut AsyncApp| {
        while changed.recv_async().await.is_ok() {
            cx.update(follow);
        }
    });
    let choice = settings::observe(cx, follow);
    let following = Following {
        network,
        in_front: true,
        mobile_data: MobileData::NotSaid,
        waiting: false,
        not_deleted: None,
        _choice: choice,
        _network: on_another_network,
    };
    cx.set_global(following);
    follow(cx);
}

/// Playback is part of the iOS recording session.
fn source() -> dictation_ui::Source {
    dictation_ui::Source {
        ready: |cx| dictating(cx).model.is_ready(),
        record,
        uses_microphone: dictation_model::uses_microphone,
        quiets: |_, _| false,
        keep: recordings::keep,
        sent: recordings::sent,
    }
}

fn record(hints: dictation::Hints, cx: &App) -> Option<dictation_ui::Listening> {
    let chosen = settings::get(cx);
    let dictating = dictating(cx);
    let options = sound::MicrophoneOptions {
        choice: chosen.dictation_microphone.clone(),
        pause_media: chosen.pause_media_while_dictating,
    };
    let audio = dictating.audio.for_recording(options, cx);
    let language = chosen.dictation_language;
    let (copy, taken) = if recordings::keeps(cx) {
        let (copy, audio) = flume::unbounded();
        (Some(copy), Some(dictation_ui::Taken { audio, language }))
    } else {
        (None, None)
    };
    let _owner = crate::diagnostics::recording(cx);
    let (recording, updates) = dictating.model.record_with_diagnostics(audio, hints, language, copy)?;
    Some(dictation_ui::Listening { recording, updates, taken })
}

/// A test's app holds dictation only once the test says.
pub(crate) fn is_held(cx: &App) -> bool {
    cx.has_global::<Following>()
}

fn follow(cx: &mut App) {
    let on = settings::get(cx).dictation == Choice::On;
    let model = dictating(cx).model.clone();
    let following = cx.global_mut::<Following>();
    if !on {
        following.mobile_data = MobileData::NotSaid;
    }
    let wanted = on && following.in_front;
    let needs_downloading = wanted && model.runs_here() == Some(Ok(())) && !model.files().is_here(model.dir());
    let allowed = following.mobile_data == MobileData::Download;
    let waiting = needs_downloading && following.network.on_mobile_data() && !allowed;
    following.waiting = waiting;
    if wanted && !waiting {
        model.turn_on();
    } else {
        // What's being dictated ends first, as the model it's heard with goes.
        if !matches!(model.readiness(), dictation::Readiness::Off) {
            dictation_ui::unavailable(cx);
        }
        model.turn_off();
    }
    // Has views observing `Following` draw again, for whether it's waiting.
    cx.update_global::<Following, _>(|_, _| {});
}

pub(crate) fn in_front(in_front: bool, cx: &mut App) {
    if !is_held(cx) || cx.global::<Following>().in_front == in_front {
        return;
    }
    cx.global_mut::<Following>().in_front = in_front;
    dictating(cx).model.visibility_changed(in_front);
    tracing::info!(name: "app.visibility_changed", in_front, "The app changed visibility");
    if in_front {
        return follow(cx);
    }
    let heard = dictation_ui::finish(cx);
    if heard.is_none() {
        follow(cx);
    }
    finish_then_follow(heard, background::keep_running("Finishing what was dictated"), cx);
}

/// Use the time iOS gives to finish dictation and save it, even if Stop or Cancel came just before leaving the app.
fn finish_then_follow<Running: 'static>(heard: Option<Task<()>>, keep_running: impl Fn() -> Running, cx: &mut App) {
    let running = keep_running();
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Some(heard) = heard {
            heard.await;
            cx.update(follow);
        }
        let saved = cx.update(|cx| cx.try_global::<recordings::Recordings>().map(recordings::Recordings::written));
        let settings = cx.update(|cx| cx.global::<settings::Settings>().saved());
        cx.update(|cx| crate::diagnostics::flush(cx)).await;
        let _ = settings.recv_async().await;
        if let Some(saved) = saved {
            let _ = saved.recv_async().await;
        }
        drop(running);
    })
    .detach();
}

pub(crate) fn choose(choice: Choice, cx: &mut App) {
    settings::change(cx, |chosen| chosen.dictation = choice);
    if choice == Choice::On && would_wait_for_wifi(cx) {
        cx.update_global::<Following, _>(|following, _| following.mobile_data = MobileData::Asking);
    }
}

pub(crate) fn asking(cx: &App) -> bool {
    cx.try_global::<Following>().is_some_and(|following| following.mobile_data == MobileData::Asking)
}

/// Putting the question away answers `false`, to wait for Wi-Fi.
pub(crate) fn answer(download_now: bool, cx: &mut App) {
    if download_now {
        download_on_mobile_data(cx);
    } else {
        cx.update_global::<Following, _>(|following, _| following.mobile_data = MobileData::NotSaid);
    }
}

fn would_wait_for_wifi(cx: &App) -> bool {
    let Some(following) = cx.try_global::<Following>() else { return false };
    let model = &dictating(cx).model;
    let needs_downloading = model.runs_here() == Some(Ok(())) && !model.files().is_here(model.dir());
    needs_downloading && following.network.on_mobile_data() && following.mobile_data != MobileData::Download
}

fn download_on_mobile_data(cx: &mut App) {
    cx.global_mut::<Following>().mobile_data = MobileData::Download;
    follow(cx);
}

pub(crate) fn runs_here(cx: &App) -> bool {
    is_held(cx) && dictating(cx).model.runs_here() == Some(Ok(()))
}

pub(crate) fn redraw<V: 'static>(cx: &mut Context<V>) -> [Subscription; 3] {
    [
        dictation_model::observe(cx, |_, cx| cx.notify()),
        dictation_model::observe_progress(cx, |_, _| true),
        cx.observe_global::<Following>(|_, cx| cx.notify()),
    ]
}

/// Waiting for Wi-Fi is said only where the model runs, so a phone that can't run it says that instead.
pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let model = &dictating(cx).model;
    let here = Here { name: HERE, retry: dictation_model::retry, delete: delete_the_model };
    if cx.global::<Following>().waiting {
        return Some(waiting(model));
    }
    dictation_status::status_box(model, &here)
}

fn waiting(model: &Model) -> StatusBox {
    let (done_bytes, total_bytes) = (model.bytes_on_disk(), model.files().size_bytes());
    let detail = if done_bytes == 0 {
        format!("{} GB to download.", gigabytes(total_bytes))
    } else {
        format!("{} of {} GB, so far.", gigabytes(done_bytes), gigabytes(total_bytes))
    };
    #[expect(clippy::cast_precision_loss, reason = "a bar's width needs nothing like 2^24 steps")]
    let done = done_bytes as f32 / total_bytes.max(1) as f32;
    let action = Action {
        id: DOWNLOAD_ON_MOBILE_DATA,
        label: "Download on mobile data",
        off: false,
        act: download_on_mobile_data,
    };
    StatusBox {
        id: STATUS,
        icon: Lucide::Wifi,
        tone: Tone::Quiet,
        lead: Some("Waiting for Wi-Fi.".into()),
        detail: detail.into(),
        progress: (done_bytes > 0).then_some(done),
        action: Some(action),
    }
}

pub(crate) fn not_deleted(cx: &App) -> Option<SharedString> {
    cx.try_global::<Following>().and_then(|following| following.not_deleted.clone())
}

fn delete_the_model(cx: &mut App) {
    if dictating(cx).model.is_deleting() {
        return;
    }
    if settings::get(cx).dictation == Choice::On {
        settings::change(cx, |chosen| chosen.dictation = Choice::Off);
    }
    cx.update_global::<Following, _>(|following, _| following.not_deleted = None);
    let Some(told) = dictating(cx).model.delete() else { return };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let why = match told.recv_async().await {
            Ok(Ok(())) => return,
            Ok(Err(why)) => why.to_string(),
            Err(_) => "the thread deleting it stopped".to_string(),
        };
        let said = SharedString::from(format!("Couldn't delete the model: {why}."));
        cx.update(|cx| cx.update_global::<Following, _>(|following, _| following.not_deleted = Some(said)));
    })
    .detach();
}

#[cfg(feature = "testing")]
pub fn use_model(data_dir: &Path, setup: Setup, network: Arc<dyn Network>, cx: &mut App) {
    crate::recordings::start(data_dir, cx);
    begin(Model::new(setup), AudioSource::Fed, network, cx);
}

#[cfg(feature = "testing")]
pub fn readiness(cx: &App) -> dictation::Readiness {
    dictating(cx).model.readiness()
}

#[cfg(feature = "testing")]
pub fn is_waiting(cx: &App) -> bool {
    cx.global::<Following>().waiting && matches!(dictating(cx).model.readiness(), dictation::Readiness::Off)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use dictation::fake::FakeEngine;
    use dictation::{Engine, EngineError, Readiness};
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::network::Told;

    /// Long enough for a thread to load a stand-in engine.
    const LIMIT: Duration = Duration::from_secs(10);

    fn on(cx: &mut TestAppContext) {
        on_loading(cx, Arc::new(|_| Ok(Box::new(FakeEngine::new(&[])) as Box<dyn Engine>)));
    }

    fn on_loading(cx: &mut TestAppContext, load: Load) {
        // The model loads on a separate thread.
        cx.executor().allow_parking();
        cx.update(|cx| {
            settings::hold(settings::Settings::in_memory(), cx);
            let files = models::ModelFiles { repository: "none", revision: "none", files: &[] };
            let dir = std::env::temp_dir().join("phone-dictating-unused");
            let runs_here = dictation::RunsHere::Known(Ok(()));
            let setup = Setup { files, dir, from: String::new(), load, runs_here };
            begin(Model::new(setup), AudioSource::Fed, Arc::new(Told::on_wifi()), cx);
        });
        cx.update(|cx| settings::change(cx, |chosen| chosen.dictation = Choice::On));
    }

    fn readiness(cx: &mut TestAppContext) -> Readiness {
        cx.update(|cx| dictating(cx).model.readiness())
    }

    #[gpui_kit::test]
    fn the_model_is_let_go_of_in_the_background_and_loaded_again_in_front(cx: &mut TestAppContext) {
        on(cx);
        assert!(!matches!(readiness(cx), Readiness::Off), "on once it's chosen");

        cx.update(|cx| in_front(false, cx));
        assert!(matches!(readiness(cx), Readiness::Off), "let go of in the background");

        cx.update(|cx| in_front(true, cx));
        assert!(!matches!(readiness(cx), Readiness::Off), "on again in front");
    }

    /// Time to run in the background, as iOS gives, counted while it's held.
    struct Running(Arc<AtomicUsize>);

    impl Drop for Running {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[gpui_kit::test]
    fn a_load_under_way_as_the_app_goes_to_the_background_keeps_it_running_until_the_load_ends(
        cx: &mut TestAppContext,
    ) {
        let (open, gate) = flume::unbounded::<()>();
        let load: Load = Arc::new(move |_| {
            gate.recv_timeout(LIMIT).map_err(|_| EngineError("nothing opened the gate".to_string()))?;
            Ok(Box::new(FakeEngine::new(&[])) as Box<dyn Engine>)
        });
        let running = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&running);
        let keep_running = move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Running(Arc::clone(&counted))
        };
        on_loading(cx, finishing(load, keep_running));
        waiting::thread::until(LIMIT, "it to keep running while it loads", || running.load(Ordering::SeqCst) == 1);

        cx.update(|cx| in_front(false, cx));
        assert!(matches!(readiness(cx), Readiness::Off), "let go of in the background");
        assert_eq!(running.load(Ordering::SeqCst), 1, "it keeps running until the load ends");

        open.send(()).unwrap();
        waiting::thread::until(LIMIT, "the load to end, and with it the time", || running.load(Ordering::SeqCst) == 0);
    }
}
