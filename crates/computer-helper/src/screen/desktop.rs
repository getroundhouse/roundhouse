use std::future::ready;

use crate::driver::{AppWindow, Driver};

/// The person's desktop, where the apps a chat opens put their windows, since Cua makes a separate display for a chat
/// only on a Mac. Pretend apps, which a test uses on any system, put theirs nowhere.
pub(crate) struct Screen;

impl Screen {
    /// Ready at once, where a Mac's waits for the chat's display.
    pub(crate) fn make(_driver: &impl Driver) -> impl Future<Output = Result<Self, String>> {
        ready(Ok(Self))
    }

    /// Leaves each window where its app put it.
    #[expect(
        clippy::unused_self,
        reason = "it takes the place of a Mac's, which moves windows onto the chat's display"
    )]
    pub(crate) fn hold(
        &self,
        _driver: &impl Driver,
        _pid: u32,
        _windows: &mut [AppWindow],
    ) -> impl Future<Output = ()> {
        ready(())
    }
}
