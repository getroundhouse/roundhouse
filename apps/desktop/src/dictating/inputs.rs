//! The picker reads a fresh list when opened. Only the capture thread decides which device to record.

use gpui_kit::{App, AppContext as _, Task, Window};
use sound::{MicrophoneChoice, MicrophoneError, Microphones};

use crate::settings::{change, get};

pub(crate) const DEFAULT: &str = "System default";

pub(crate) fn current_name(mic: MicrophoneChoice, cx: &App) -> Task<Result<String, MicrophoneError>> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(devices) = cx.try_global::<TestInputs>() {
        return Task::ready(devices.inputs.name_of(&mic));
    }
    cx.background_spawn(async move { mic.current_name() })
}

fn list(cx: &App) -> Task<Result<Microphones, MicrophoneError>> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(devices) = cx.try_global::<TestInputs>() {
        devices.reads.set(devices.reads.get() + 1);
        return Task::ready(Ok(devices.inputs.clone()));
    }
    cx.background_spawn(async { Microphones::list() })
}

fn select(choice: Option<MicrophoneChoice>, cx: &mut App) {
    change(cx, |settings| settings.dictation_microphone = choice);
}

pub(crate) fn menu(menu: look::Menu, window: &mut Window, cx: &mut App) -> look::Menu {
    menu_updating(menu, window, cx, |_, _| {})
}

pub(crate) fn menu_updating(
    menu: look::Menu,
    window: &Window,
    cx: &mut App,
    update: impl FnOnce(&Microphones, &mut App) + 'static,
) -> look::Menu {
    menu.loading("Looking for microphones…", list(cx), window, cx, move |menu, result, cx| {
        if let Ok(inputs) = &result {
            update(inputs, cx);
        }
        choices(menu, result, cx)
    })
}

fn choices(mut menu: look::Menu, result: Result<Microphones, MicrophoneError>, cx: &mut App) -> look::Menu {
    let saved = get(cx).dictation_microphone;
    let default = match result.as_ref().ok().and_then(|inputs| inputs.default_name.as_ref()) {
        Some(name) => format!("{DEFAULT} ({name})"),
        None => DEFAULT.to_string(),
    };
    menu = menu.row(look::menu_row(default).chosen(saved.is_none()).on_choose(|_, cx| select(None, cx)));
    let inputs = match result {
        Ok(inputs) => inputs.inputs,
        Err(error) => {
            tracing::warn!(name: "dictation.inputs_unavailable", %error, "Couldn't list microphones");
            return menu.label("Couldn’t list microphones. Try opening the menu again.");
        }
    };
    if !inputs.is_empty() {
        menu = menu.separator();
        for input in inputs {
            let chosen = saved.as_ref().is_some_and(|saved| saved.id == input.id);
            let row = look::menu_row(input.name.clone()).chosen(chosen);
            menu = menu.row(row.on_choose(move |_, cx| select(Some(input.clone()), cx)));
        }
    }
    menu.scrolls()
}

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct TestInputs {
    inputs: Microphones,
    reads: std::cell::Cell<usize>,
}

#[cfg(any(test, feature = "testing"))]
impl gpui_kit::Global for TestInputs {}

#[cfg(any(test, feature = "testing"))]
pub fn show_microphones(devices: Microphones, cx: &mut App) {
    cx.default_global::<TestInputs>().inputs = devices;
}

#[cfg(any(test, feature = "testing"))]
pub fn microphone_lists(cx: &App) -> usize {
    cx.global::<TestInputs>().reads.get()
}

#[cfg(any(test, feature = "testing"))]
pub(super) fn fed(saved: Option<MicrophoneChoice>, cx: &App) -> dictation::AudioIn {
    let Some(saved) = saved else { return dictation::AudioIn::Fed };
    let opened = cx.global::<TestInputs>().inputs.name_of(&saved).map(|name| sound::InputDevice {
        name: Some(name),
        sample_rate: dictation::SAMPLE_RATE,
        channels: 1,
    });
    dictation::AudioIn::FedFrom(opened)
}
