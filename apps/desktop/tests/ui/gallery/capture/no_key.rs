//! The gallery's app gets its key from no store, so it's shown failing as it does where the store gives none.

#![cfg(test)]

use desktop::app::ConnectionFailure;

use super::Driver;

impl Driver {
    pub(super) fn without_a_key(&mut self, detail: &str) {
        let view = self.view.clone();
        let failure = ConnectionFailure::NoKey(detail.to_string());
        self.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(None, failure, cx)));
    }
}
