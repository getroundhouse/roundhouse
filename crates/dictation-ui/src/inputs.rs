//! The menu reads a fresh list on demand. Only the capture thread opens the chosen microphone.

use dictation::AudioIn;
use gpui_kit::{
    AnyElement, App, AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _, Task, Window, div,
};
use look::{Reach, RightClickMenu as _};
use sound::{MicrophoneChoice, MicrophoneError, MicrophoneOptions, Microphones};

pub const INPUT: &str = "settings-microphone";
pub const DEFAULT: &str = "System default";
pub const LOADING: &str = "Looking for microphones…";
pub const UNAVAILABLE: &str = "Couldn’t list microphones. Try again.";

/// Only the source stays with the model. Each recording gets the settings in effect when it starts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AudioSource {
    Microphone,
    #[cfg(any(test, feature = "testing"))]
    Fed,
}

impl AudioSource {
    pub fn for_recording(self, options: MicrophoneOptions, cx: &App) -> AudioIn {
        match (self, cx) {
            (Self::Microphone, _) => AudioIn::Microphone(options),
            #[cfg(any(test, feature = "testing"))]
            (Self::Fed, cx) => fed(options, cx),
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub fn current_name(mic: MicrophoneChoice, cx: &App) -> Task<Result<String, MicrophoneError>> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(devices) = cx.try_global::<TestInputs>() {
        return Task::ready(devices.inputs.name_of(&mic));
    }
    cx.background_spawn(async move { mic.current_name() })
}

pub fn list(cx: &App) -> Task<Result<Microphones, MicrophoneError>> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(devices) = cx.try_global::<TestInputs>() {
        devices.reads.set(devices.reads.get() + 1);
        return Task::ready(Ok(devices.inputs.clone()));
    }
    cx.background_spawn(async { Microphones::list() })
}

/// Each app owns its preference. Read it when the list arrives in case it changed while the menu was loading.
#[derive(Clone, Copy)]
pub struct Picker {
    pub saved: fn(&App) -> Option<MicrophoneChoice>,
    pub select: fn(Option<MicrophoneChoice>, &mut App),
}

impl Picker {
    pub fn on_button(self, button: impl IntoElement, window: &Window) -> AnyElement {
        div()
            .id("pick-input")
            .child(button)
            .right_click_menu(move |menu, window, cx| self.menu(menu.label("Microphone"), window, cx), window)
            .into_any_element()
    }

    pub fn menu(self, menu: look::Menu, window: &Window, cx: &mut App) -> look::Menu {
        self.menu_updating(menu, window, cx, |_, _| {})
    }

    pub fn menu_updating(
        self,
        menu: look::Menu,
        window: &Window,
        cx: &mut App,
        update: impl FnOnce(&Microphones, &mut App) + 'static,
    ) -> look::Menu {
        let reach = Reach::of(window);
        menu.loading(LOADING, list(cx), window, cx, move |menu, result, cx| {
            if let Ok(inputs) = &result {
                update(inputs, cx);
            }
            let saved = (self.saved)(cx);
            let default = match result.as_ref().ok().and_then(|inputs| inputs.default_name.as_ref()) {
                Some(name) => format!("{DEFAULT} ({name})"),
                None => DEFAULT.to_string(),
            };
            let select = self.select;
            let row = look::menu_row(default).chosen(saved.is_none()).on_choose(move |_, cx| select(None, cx));
            let mut menu = menu.row(row);
            let devices = match result {
                Ok(inputs) => inputs,
                Err(error) => {
                    tracing::warn!(name: "dictation.inputs_unavailable", %error, "Couldn't list microphones");
                    return menu.label(match reach {
                        Reach::Desk => "Couldn’t list microphones. Try opening the menu again.",
                        Reach::Handheld => UNAVAILABLE,
                    });
                }
            };
            // Desktop shows the disconnection beside the picker. Handheld shows it inside the menu.
            let missing = saved.as_ref().filter(|mic| reach == Reach::Handheld && devices.name_of(mic).is_err());
            if !devices.inputs.is_empty() || missing.is_some() {
                menu = menu.separator();
            }
            for input in devices.inputs {
                let chosen = saved.as_ref().is_some_and(|mic| mic.id == input.id);
                let row = look::menu_row(input.name.clone()).chosen(chosen);
                menu = menu.row(row.on_choose(move |_, cx| select(Some(input.clone()), cx)));
            }
            if let Some(mic) = missing {
                let label = format!("{} (disconnected)", mic.name);
                menu = menu.row(look::menu_row(label).chosen(true).off(true));
            }
            menu.scrolls()
        })
    }
}

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct TestInputs {
    inputs: Microphones,
    reads: std::cell::Cell<usize>,
    last: std::cell::RefCell<Option<MicrophoneOptions>>,
    holding: std::cell::Cell<bool>,
    held: std::cell::RefCell<Vec<(flume::Sender<Opened>, Opened)>>,
}

#[cfg(any(test, feature = "testing"))]
type Opened = Result<sound::InputDevice, MicrophoneError>;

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
pub fn last_recording(cx: &App) -> Option<MicrophoneOptions> {
    cx.global::<TestInputs>().last.borrow().clone()
}

/// A chosen microphone that starts recording from now on stays opening until [`finish_openings`].
#[cfg(any(test, feature = "testing"))]
pub fn hold_openings(cx: &mut App) {
    cx.default_global::<TestInputs>().holding.set(true);
}

#[cfg(any(test, feature = "testing"))]
pub fn finish_openings(cx: &mut App) {
    let test = cx.default_global::<TestInputs>();
    test.holding.set(false);
    for (open, opened) in test.held.take() {
        let _ = open.send(opened);
    }
}

#[cfg(any(test, feature = "testing"))]
fn fed(options: MicrophoneOptions, cx: &App) -> AudioIn {
    if let Some(test) = cx.try_global::<TestInputs>() {
        test.last.replace(Some(options.clone()));
    }
    let Some(saved) = options.choice else { return AudioIn::Fed };
    // One that isn't connected records from the system's default, as a real one does.
    let inputs = &cx.global::<TestInputs>().inputs;
    let name = inputs.name_of(&saved).ok().or_else(|| inputs.default_name.clone());
    let opened = Ok(sound::InputDevice { name, sample_rate: dictation::SAMPLE_RATE, channels: 1 });
    let (open, opening) = flume::bounded(1);
    let test = cx.global::<TestInputs>();
    if test.holding.get() {
        test.held.borrow_mut().push((open, opened));
    } else {
        let _ = open.send(opened);
    }
    AudioIn::FedFrom(opening)
}
