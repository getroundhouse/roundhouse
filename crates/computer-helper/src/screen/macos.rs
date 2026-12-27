use tracing::warn;

use crate::driver::{AppWindow, Driver, Frame, Window};

/// The chat's display, in pixels, which its screenshots are taken in one to one. As large as the browser's window.
const DISPLAY: (u32, u32) = (1440, 900);

/// The chat's display, which goes as the helper's driver ends.
pub(crate) struct Screen(Frame);

impl Screen {
    /// Makes the chat's display, once Roundhouse is found to be allowed to control other apps, macOS's Accessibility.
    pub(crate) async fn make(driver: &impl Driver) -> Result<Self, String> {
        match driver.has_accessibility().await {
            Ok(true) => {}
            Ok(false) => {
                return Err(
                    "macOS isn't letting agents use apps. In Roundhouse, open Settings → Hub settings → Permissions, \
                            which says how to allow Control other apps. Then start a new chat."
                        .to_owned(),
                );
            }
            Err(e) => return Err(format!("Roundhouse couldn't check that macOS lets it control other apps: {e}")),
        }
        let made = driver.make_display("Roundhouse", DISPLAY.0, DISPLAY.1).await;
        made.map(Self).map_err(|e| format!("Roundhouse couldn't make the chat's screen: {e}"))
    }

    /// Moves each of the app's windows that isn't on the chat's display onto it, at its top left and no larger than it.
    /// One that won't move, such as one whose size is fixed while it opens, stays where the app put it.
    pub(crate) async fn hold(&self, driver: &impl Driver, pid: u32, windows: &mut [AppWindow]) {
        let display = self.0;
        for window in windows {
            let frame = window.frame;
            if display.holds(&frame) {
                continue;
            }
            let onto = Frame {
                x: display.x,
                y: display.y,
                width: frame.width.min(display.width),
                height: frame.height.min(display.height),
            };
            match driver.move_window(Window { pid, id: window.id }, onto).await {
                Ok(()) => window.frame = onto,
                Err(e) => warn!(
                    name: "computer.window_not_moved",
                    pid,
                    window = window.id.0,
                    error = %e,
                    "Couldn't move a window onto the chat's display"
                ),
            }
        }
    }
}
