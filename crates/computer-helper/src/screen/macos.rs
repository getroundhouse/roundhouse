use cua_driver_contract::WindowInfo;
use tracing::warn;

use crate::driver::{Driver, Frame, Window};

/// The chat's display, in pixels, which its screenshots are taken in one to one. As large as the browser's window.
const DISPLAY: (u32, u32) = (1440, 900);

/// The chat's display, which Cua removes as the helper's driver ends.
pub(crate) struct Screen(Frame);

impl Screen {
    /// Makes the chat's display, once Roundhouse is found to have Accessibility, which it needs to use apps.
    pub(crate) async fn make(driver: &Driver) -> Result<Self, String> {
        match driver.has_accessibility().await {
            Ok(true) => {}
            Ok(false) => {
                return Err("Roundhouse doesn't have Accessibility, which it needs to use apps. Turn it on in System \
                            Settings, under Privacy & Security."
                    .to_owned());
            }
            Err(e) => return Err(format!("Roundhouse couldn't check that it has Accessibility: {e}")),
        }
        let made = driver.make_display("Roundhouse", DISPLAY.0, DISPLAY.1).await;
        made.map(Self).map_err(|e| format!("Roundhouse couldn't make the chat's screen: {e}"))
    }

    /// Moves each of the app's windows that isn't on the chat's display onto it, at its top left and no larger than it.
    /// One that won't move, such as one whose size is fixed while it opens, stays where the app put it.
    pub(crate) async fn hold(&self, driver: &Driver, pid: u32, windows: &mut [WindowInfo]) {
        let display = self.0;
        for window in windows {
            let bounds = &window.bounds;
            let frame = Frame { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
            if display.holds(&frame) {
                continue;
            }
            let onto = Frame {
                x: display.x,
                y: display.y,
                width: frame.width.min(display.width),
                height: frame.height.min(display.height),
            };
            match driver.move_window(Window { pid, id: window.window_id }, onto).await {
                Ok(()) => {
                    window.bounds.width = onto.width;
                    window.bounds.height = onto.height;
                }
                Err(e) => warn!(
                    name: "computer.window_not_moved",
                    pid,
                    window = window.window_id,
                    error = %e,
                    "Couldn't move a window onto the chat's display"
                ),
            }
        }
    }
}
