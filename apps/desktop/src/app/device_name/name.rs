use gpui_kit::{App, AppContext as _, Task};
use protocol::pairing::clean_device_name;

use crate::machine::Machine;

const FALLBACK: &str = "Roundhouse desktop";

/// The link reads the system name on each connection, so it picks up a rename while the app is open.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeviceName {
    given: Option<String>,
}

impl DeviceName {
    /// Read off the main thread, since on a Mac this can run `scutil`.
    pub(crate) fn read(&self) -> String {
        let name = self.given.clone().unwrap_or_else(super::system::computer_name);
        clean_device_name(&name, FALLBACK)
    }
}

/// Sets the name the app gives this device, so no machine's own name enters a screenshot or fixture.
#[cfg(any(test, feature = "testing"))]
pub fn the_device_name_is(name: impl Into<String>, cx: &mut App) {
    crate::machine::given(cx).name = DeviceName { given: Some(name.into()) };
}

pub(crate) fn read_in_background(cx: &App) -> Task<String> {
    let name = Machine::of(cx).name;
    cx.background_spawn(async move { name.read() })
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use protocol::pairing::{MAX_DEVICE_NAME_CHARS, device_name_from};

    use super::*;

    #[test]
    fn clean_trims_strips_controls_and_falls_back_when_empty() {
        assert_eq!(clean_device_name("  Ada’s MacBook Air \n", FALLBACK), "Ada’s MacBook Air");
        assert_eq!(clean_device_name("Ada\u{202e}riA\u{feff}", FALLBACK), "AdariA");
        assert_eq!(clean_device_name("   \n\t ", FALLBACK), FALLBACK);
        assert_eq!(clean_device_name(&"a".repeat(140), FALLBACK).chars().count(), MAX_DEVICE_NAME_CHARS);
    }

    #[test]
    fn this_machines_own_name_cleans_to_one_a_hub_accepts() {
        let cleaned = DeviceName::default().read();
        assert!(device_name_from(&cleaned).is_ok(), "{cleaned:?}");
    }

    #[gpui_kit::test]
    fn background_lookup_resolves_after_spawning(cx: &mut TestAppContext) {
        cx.update(|cx| the_device_name_is("  Ada’s MacBook Air\n", cx));
        let (tx, rx) = flume::bounded(1);
        cx.update(|cx| {
            let task = read_in_background(cx);
            cx.spawn(async move |_| {
                let _ = tx.send(task.await);
            })
            .detach();
        });
        assert!(rx.try_recv().is_err(), "resolved on the background executor, not synchronously");
        cx.run_until_parked();
        assert_eq!(rx.try_recv().unwrap(), "Ada’s MacBook Air");
    }
}
