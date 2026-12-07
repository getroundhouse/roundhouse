//! Whether Space is down, by the system's word rather than by the keys the app has heard, since letting go of it while
//! another app is in front, even for a moment, tells only that app.

use gpui_kit::{App, Global};

#[derive(Clone, Copy)]
struct Keyboard {
    space_is_down: fn(&App) -> Option<bool>,
    ask_to_see: fn(&mut App),
}

impl Global for Keyboard {}

impl Keyboard {
    const NONE: Self = Self { space_is_down: |_| None, ask_to_see: |_| {} };

    fn of(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::NONE)
    }
}

pub fn watch_keyboard(cx: &mut App) {
    cx.set_global(Keyboard {
        space_is_down: |_| system::space_is_down(),
        ask_to_see: |_| system::ask_to_monitor_input(),
    });
}

/// `None` where the system won't say, as a Mac won't to an app not let monitor input.
pub(crate) fn space_is_down(cx: &App) -> Option<bool> {
    (Keyboard::of(cx).space_is_down)(cx)
}

pub(crate) fn ask_to_see_the_keyboard(cx: &mut App) {
    (Keyboard::of(cx).ask_to_see)(cx);
}

#[cfg(any(test, feature = "testing"))]
struct Said {
    space: Option<bool>,
    asked: bool,
}

#[cfg(any(test, feature = "testing"))]
impl Global for Said {}

#[cfg(any(test, feature = "testing"))]
fn said(cx: &mut App) -> &mut Said {
    if !cx.has_global::<Said>() {
        cx.set_global(Said { space: Some(false), asked: false });
        cx.set_global(Keyboard {
            space_is_down: |cx| cx.try_global::<Said>().and_then(|said| said.space),
            ask_to_see: |cx| said(cx).asked = true,
        });
    }
    cx.global_mut::<Said>()
}

#[cfg(any(test, feature = "testing"))]
pub fn hold_space_down(down: bool, cx: &mut App) {
    said(cx).space = Some(down);
}

#[cfg(any(test, feature = "testing"))]
pub fn hide_the_keyboard(cx: &mut App) {
    said(cx).space = None;
}

#[cfg(any(test, feature = "testing"))]
pub fn asked_to_see_the_keyboard(cx: &App) -> bool {
    cx.try_global::<Said>().is_some_and(|said| said.asked)
}

/// Settings' Permissions page asks for leave to monitor input through this too, so the app has one way to.
#[cfg(target_os = "macos")]
pub(crate) mod system {
    use objc2_core_graphics::{
        CGEventSource, CGEventSourceStateID, CGKeyCode, CGPreflightListenEventAccess, CGRequestListenEventAccess,
    };

    /// `kVK_Space`, which is Space whatever the keyboard's layout.
    const SPACE: CGKeyCode = 0x31;

    /// What the keyboard has down, rather than what the events posted since have made of it. Without leave to monitor
    /// input, a Mac says no key is down while another app is in front, so that's taken as not knowing.
    pub(super) fn space_is_down() -> Option<bool> {
        CGPreflightListenEventAccess().then(|| CGEventSource::key_state(CGEventSourceStateID::HIDSystemState, SPACE))
    }

    /// A Mac asks only the first time, and lists the app in System Settings, switched off, for the person to switch on.
    pub fn ask_to_monitor_input() {
        if !CGPreflightListenEventAccess() {
            // Whether it may comes later, from System Settings, so what this says now isn't needed.
            let _ = CGRequestListenEventAccess();
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) mod monitoring {
    use objc2_io_kit::{IOHIDAccessType, IOHIDCheckAccess, IOHIDRequestType};
    use sound::Permission;

    /// `IOKit`, unlike Core Graphics, says whether the person has been asked at all.
    pub fn input_monitoring() -> Permission {
        match IOHIDCheckAccess(IOHIDRequestType::ListenEvent) {
            IOHIDAccessType::Granted => Permission::Allowed,
            IOHIDAccessType::Unknown => Permission::NotAsked,
            _ => Permission::Denied,
        }
    }
}

#[cfg(windows)]
mod system {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SPACE};

    /// What the keyboard has down, whichever app is in front. Windows says no key is down while another desktop is in
    /// front, such as the one that asks to run something as an administrator, so that's taken as Space let go of.
    #[expect(clippy::unnecessary_wraps, reason = "a Mac's says `None` where it isn't let monitor input")]
    pub(super) fn space_is_down() -> Option<bool> {
        // SAFETY: reads the keyboard's state, from any thread, with no pointers.
        let state = unsafe { GetAsyncKeyState(i32::from(VK_SPACE.0)) };
        // The top bit is whether it's down now. The bottom one is about earlier calls, from any app.
        Some(state < 0)
    }

    /// Windows lets any app read what the keyboard has down, so there's nothing to ask.
    pub(super) fn ask_to_monitor_input() {}
}

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    /// `None`, since an iPhone, and Linux under Wayland, tell an app nothing of the keyboard while another app is in
    /// front.
    pub(super) fn space_is_down() -> Option<bool> {
        None
    }

    /// Nothing to ask for, since the system won't say whether Space is down.
    pub(super) fn ask_to_monitor_input() {}
}
