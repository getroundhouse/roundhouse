//! The gallery starts no hub and gets its key from no store, so the app is shown failing as it does where they fail.

use desktop::app::ConnectionFailure;
use protocol::client::startup::StartupFailure;

use super::Driver;

impl Driver {
    pub(super) fn without_a_key(&mut self, detail: &str) {
        self.local_fails(ConnectionFailure::NoKey(detail.to_string()));
    }

    pub(super) fn didnt_start(&mut self, why: StartupFailure) {
        self.local_fails(ConnectionFailure::DidntStart(why));
    }

    fn local_fails(&mut self, failure: ConnectionFailure) {
        let view = self.view.clone();
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(None, failure, cx)));
    }
}
