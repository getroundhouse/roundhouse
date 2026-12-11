use std::future::ready;

use cua_driver_contract::WindowInfo;

use crate::driver::{Driver, Error};

/// The person's desktop, where the apps a chat opens put their windows, since Cua makes a separate display for a chat
/// only on a Mac.
pub(crate) struct Screen;

impl Screen {
    /// Ready at once, where a Mac's waits for the chat's display.
    pub(crate) fn make(_driver: &Driver) -> impl Future<Output = Result<Self, String>> {
        ready(Ok(Self))
    }

    /// Leaves each window where its app put it.
    #[expect(
        clippy::unused_self,
        reason = "it takes the place of a Mac's, which moves windows onto the chat's display"
    )]
    pub(crate) fn hold(
        &self,
        _driver: &Driver,
        _pid: u32,
        _windows: &mut [WindowInfo],
    ) -> impl Future<Output = Result<(), Error>> {
        ready(Ok(()))
    }
}
