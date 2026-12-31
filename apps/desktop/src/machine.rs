use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, Global};

use crate::app::TitleBar;
use crate::app::device_name::DeviceName;
use crate::lost_release::{Button, left_button};

#[derive(Clone)]
pub(crate) struct Machine {
    pub(crate) title_bar: TitleBar,
    pub(crate) left_button: fn() -> Button,
    pub(crate) name: DeviceName,
    /// As [`crate::last_input`] says, `None` where it can't be read.
    pub(crate) since_input: Arc<dyn Fn() -> Option<Duration> + Send + Sync>,
}

impl Global for Machine {}

impl Default for Machine {
    fn default() -> Self {
        Self {
            title_bar: TitleBar::OF_THE_SYSTEM,
            left_button,
            name: DeviceName::default(),
            // Even a headless window connects to WindowServer on a Mac if it asks when someone last used the computer.
            since_input: Arc::new(|| None),
        }
    }
}

impl Machine {
    pub(crate) fn this_one() -> Self {
        Self { since_input: crate::last_input::this_computers(), ..Self::default() }
    }

    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }
}

#[cfg(any(test, feature = "testing"))]
pub(crate) fn given(cx: &mut App) -> &mut Machine {
    cx.default_global()
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn a_headless_window_has_no_last_input_unless_given_one(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert_eq!((Machine::of(cx).since_input)(), None);

            crate::app::device_name::the_device_name_is("Test Mac", cx);
            assert_eq!((Machine::of(cx).since_input)(), None);

            crate::last_input::last_input_was(Some(Duration::ZERO), cx);
            assert_eq!((Machine::of(cx).since_input)(), Some(Duration::ZERO));
        });
    }
}
