//! Dictation's model on the phone, held as every app holds it, which follows the person's choice in Settings, as
//! `docs/spec/mobile.md` says. It's on only while the app is in front, since iOS suspends an app soon after it leaves
//! the screen, and the model takes 1.4 GB of what iOS lets the app use. And it downloads only on Wi-Fi, unless the
//! person said to download it on mobile data, which holds until it's off: until then it waits, and says so.

use std::path::Path;
use std::sync::Arc;

use client_core::this_device::Choice;
use client_ui::dictation_model::{self, dictating};
use client_ui::dictation_status::{self, Here, STATUS, gigabytes};
use client_ui::{Action, StatusBox, Tone};
use dictation::{AudioIn, Model, Setup};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, AsyncApp, BorrowAppContext as _, Context, Global, SharedString, Subscription, Task};

use crate::network::Network;
use crate::settings;

/// This device, as what's said of the model names it.
pub(crate) const HERE: &str = "this iPhone";

/// Why the model can't run on a phone whose `runs_here` says no.
const CANT_RUN: &str = "Its model needs more memory than iOS lets the app use here.";

/// The button under the box that downloads the model while the phone waits for Wi-Fi, for tests to find it by.
pub const DOWNLOAD_ON_MOBILE_DATA: &str = "dictation-download-on-mobile-data";

/// What the app holds of dictation's model, beside the model.
struct Following {
    network: Arc<dyn Network>,
    /// The app is in front, rather than in the background, where iOS soon suspends it.
    in_front: bool,
    /// What the person said of downloading the model on mobile data.
    mobile_data: MobileData,
    /// Dictation is on, and its model isn't here, but the phone is on mobile data, so it waits for Wi-Fi.
    waiting: bool,
    /// Why the model couldn't be deleted, until it's tried again.
    not_deleted: Option<SharedString>,
    _choice: Subscription,
    _network: Task<()>,
}

impl Global for Following {}

/// What the person said of downloading the model on mobile data.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MobileData {
    /// Nothing, so it waits for Wi-Fi.
    NotSaid,
    /// It's asked, over the screen, since dictation was just turned on.
    Asking,
    /// To download it, which holds until dictation is off.
    Download,
}

/// Has dictation follow the person's choice, with the model kept in `data_dir`, downloading it only while `network`
/// isn't mobile data, unless they say to. Once, as the app starts.
pub fn start(data_dir: &Path, network: Arc<dyn Network>, cx: &mut App) {
    let model = Model::new(Setup::nemotron(data_dir.join("dictation").join("nemotron")));
    begin(model, AudioIn::Microphone, network, cx);
}

fn begin(model: Model, audio: AudioIn, network: Arc<dyn Network>, cx: &mut App) {
    // A recording of the model held before can't go on with this one.
    dictation_ui::unavailable(cx);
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

/// What the composer dictates with: the phone's model, as it stands, in the language chosen. The phone keeps nothing
/// of what's dictated, so there's nothing to keep or say was sent, and iOS quiets what's playing itself, as the
/// recording's audio session asks, so there's no quieting to choose.
fn source() -> dictation_ui::Source {
    dictation_ui::Source {
        ready: |cx| dictating(cx).model.is_ready(),
        record,
        uses_microphone: |cx| dictating(cx).audio == AudioIn::Microphone,
        quiets: |_, _| false,
        keep: |_, _| {},
        sent: |_, _| {},
    }
}

/// Starts a recording biased toward `hints`, in the language chosen, once the model is ready.
fn record(hints: dictation::Hints, cx: &App) -> Option<dictation_ui::Listening> {
    let dictation_model::Dictating { model, audio, .. } = dictating(cx);
    let (recording, updates) = model.record(*audio, hints, settings::get(cx).dictation_language)?;
    Some(dictation_ui::Listening { recording, updates, taken: None })
}

/// Whether the app holds dictation, which a phone running the app holds once it starts, and a test only once it says.
pub(crate) fn is_held(cx: &App) -> bool {
    cx.has_global::<Following>()
}

/// Turns the model on or off as the person chose, while the app is in front, and on Wi-Fi unless they said otherwise
/// or the model is already here.
fn follow(cx: &mut App) {
    let on = settings::get(cx).dictation == Choice::On;
    let model = dictating(cx).model.clone();
    let following = cx.global_mut::<Following>();
    if !on {
        following.mobile_data = MobileData::NotSaid;
    }
    let wanted = on && following.in_front;
    let needs_downloading = wanted && model.runs_here() && !model.files().is_here(model.dir());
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
    // What shows whether it's waiting draws again, as what shows the model does once the model changes.
    cx.update_global::<Following, _>(|_, _| {});
}

/// The app has come in front, or gone to the background, where the model is let go of.
pub(crate) fn in_front(in_front: bool, cx: &mut App) {
    if !is_held(cx) || cx.global::<Following>().in_front == in_front {
        return;
    }
    cx.global_mut::<Following>().in_front = in_front;
    follow(cx);
}

/// Turns dictation on, or off, or has it ask first, as the person chose, in Settings or with Turn on or Hide the
/// microphone. On asks first whether to download the model on mobile data, when it would, and is on, waiting for
/// Wi-Fi, until they answer.
pub(crate) fn choose(choice: Choice, cx: &mut App) {
    settings::change(cx, |chosen| chosen.dictation = choice);
    if choice == Choice::On && would_wait_for_wifi(cx) {
        cx.update_global::<Following, _>(|following, _| following.mobile_data = MobileData::Asking);
    }
}

/// Whether to download the model on mobile data is asked, over whatever screen is in front.
pub(crate) fn asking(cx: &App) -> bool {
    cx.try_global::<Following>().is_some_and(|following| following.mobile_data == MobileData::Asking)
}

/// The person's answer to whether to download the model on mobile data: now, or wait for Wi-Fi, which putting the
/// question away is too.
pub(crate) fn answer(download_now: bool, cx: &mut App) {
    if download_now {
        download_on_mobile_data(cx);
    } else {
        cx.update_global::<Following, _>(|following, _| following.mobile_data = MobileData::NotSaid);
    }
}

/// Whether turning dictation on now would wait for Wi-Fi, which the app asks about first. A phone that can't run the
/// model never downloads it.
fn would_wait_for_wifi(cx: &App) -> bool {
    let Some(following) = cx.try_global::<Following>() else { return false };
    let model = &dictating(cx).model;
    let needs_downloading = model.runs_here() && !model.files().is_here(model.dir());
    needs_downloading && following.network.on_mobile_data() && following.mobile_data != MobileData::Download
}

/// Downloads the model now, on mobile data, as the person said to.
fn download_on_mobile_data(cx: &mut App) {
    cx.global_mut::<Following>().mobile_data = MobileData::Download;
    follow(cx);
}

/// Whether this phone can run the model, so Settings offers dictation.
pub(crate) fn runs_here(cx: &App) -> bool {
    is_held(cx) && dictating(cx).model.runs_here()
}

/// Has a view drawn again whenever how dictation stands changes, or whether it waits for Wi-Fi.
pub(crate) fn redraw<V: 'static>(cx: &mut Context<V>) -> [Subscription; 3] {
    [
        dictation_model::observe(cx, |_, cx| cx.notify()),
        dictation_model::observe_progress(cx, |_, _| true),
        cx.observe_global::<Following>(|_, cx| cx.notify()),
    ]
}

/// How dictation stands, as a box, when there's something to say, as on every device, or that it waits for Wi-Fi.
/// A phone that can't run the model says so whatever's chosen, since that's why Settings has nothing else.
pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let model = &dictating(cx).model;
    let here = Here { name: HERE, cant_run: CANT_RUN, retry: dictation_model::retry, delete: delete_the_model };
    if !model.runs_here() {
        return Some(dictation_status::cant_run(&here));
    }
    if cx.global::<Following>().waiting {
        return Some(waiting(model));
    }
    dictation_status::status_box(model, &here)
}

/// That it waits for Wi-Fi, with how much of the model it has so far, and the button that downloads it anyway.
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

/// Why the model couldn't be deleted, the last time it was asked to be.
pub(crate) fn not_deleted(cx: &App) -> Option<SharedString> {
    cx.try_global::<Following>().and_then(|following| following.not_deleted.clone())
}

/// Deletes every revision of the model's files, turning dictation off first if it's on, as `dictation::Model::delete`
/// says. If they can't all be deleted, Settings says why.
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

/// Has dictation use the model `setup` says, downloading it only while `network` isn't mobile data, unless the person
/// says to. Each recording hears only what a test gives it.
#[cfg(feature = "testing")]
pub fn use_model(setup: Setup, network: Arc<dyn Network>, cx: &mut App) {
    begin(Model::new(setup), AudioIn::Fed, network, cx);
}

/// How dictation stands, for a test to wait for.
#[cfg(feature = "testing")]
pub fn readiness(cx: &App) -> dictation::Readiness {
    dictating(cx).model.readiness()
}

/// Whether the model is let go of, and dictation waits for Wi-Fi.
#[cfg(feature = "testing")]
pub fn is_waiting(cx: &App) -> bool {
    cx.global::<Following>().waiting && matches!(dictating(cx).model.readiness(), dictation::Readiness::Off)
}

#[cfg(test)]
mod tests {
    use dictation::Readiness;
    use dictation::fake::FakeEngine;
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::network::Told;

    /// Dictation on, with a model that has no files, so it's ready as soon as it's loaded.
    fn on(cx: &mut TestAppContext) {
        // The model loads on a thread of its own.
        cx.executor().allow_parking();
        cx.update(|cx| {
            settings::hold(settings::Settings::in_memory(), cx);
            let files = models::ModelFiles { repository: "none", revision: "none", files: &[] };
            let load: dictation::Load = Arc::new(|_| Ok(Box::new(FakeEngine::new(&[])) as Box<dyn dictation::Engine>));
            let dir = std::env::temp_dir().join("phone-dictating-unused");
            let setup = Setup { files, dir, from: String::new(), load, runs_here: || true };
            begin(Model::new(setup), AudioIn::Fed, Arc::new(Told::on_wifi()), cx);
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
}
