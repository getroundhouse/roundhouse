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

impl Machine {
    pub(crate) fn this_one() -> Self {
        Self {
            title_bar: TitleBar::OF_THE_SYSTEM,
            left_button,
            name: DeviceName::default(),
            since_input: crate::last_input::this_computers(),
        }
    }

    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_else(Self::this_one)
    }
}

#[cfg(any(test, feature = "testing"))]
pub(crate) fn given(cx: &mut App) -> &mut Machine {
    if !cx.has_global::<Machine>() {
        cx.set_global(Machine::this_one());
    }
    cx.global_mut::<Machine>()
}
