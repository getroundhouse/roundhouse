//! How long since someone last typed, clicked or moved the pointer on this computer, in any app, which says whether
//! they could be working in this one.

use std::sync::Arc;
use std::time::Duration;

/// A test's computer is used `ago`, or can't say when, as Linux can't.
#[cfg(any(test, feature = "testing"))]
pub fn last_input_was(ago: Option<Duration>, cx: &mut gpui_kit::App) {
    crate::machine::given(cx).since_input = Arc::new(move || ago);
}

pub(crate) fn this_computers() -> Arc<dyn Fn() -> Option<Duration> + Send + Sync> {
    Arc::new(system::since_input)
}

#[cfg(target_os = "macos")]
mod system {
    use std::time::Duration;

    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

    /// `kCGAnyInputEventType`, which the bindings don't name, since the header makes it with a macro.
    const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

    /// What the keyboard, mouse and trackpad sent, not what an app posted, such as an agent using the computer.
    pub(super) fn since_input() -> Option<Duration> {
        let seconds = CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::HIDSystemState, ANY_INPUT);
        Duration::try_from_secs_f64(seconds).ok()
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::time::Duration;

    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    /// Input in this session, including what an app sends as input, such as an agent using the computer.
    pub(super) fn since_input() -> Option<Duration> {
        let mut last = LASTINPUTINFO { cbSize: u32::try_from(size_of::<LASTINPUTINFO>()).ok()?, dwTime: 0 };
        // SAFETY: it writes only to `last`, whose size it's told.
        if unsafe { GetLastInputInfo(&raw mut last) } == 0 {
            return None;
        }
        // SAFETY: it takes nothing.
        let now = unsafe { GetTickCount() };
        // Both count milliseconds since Windows started and wrap together after 49 days, which the difference holds
        // across.
        Some(Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime))))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    use std::time::Duration;

    /// Linux has no one way to read it across its desktops and display servers, so the app is taken to be in use for as
    /// long as its window is open.
    pub(super) fn since_input() -> Option<Duration> {
        None
    }
}
