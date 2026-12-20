use std::collections::HashMap;

use parking_lot::Mutex;
use protocol::model::ToolServerId;
use tool_sign_in::Registration;

/// An authorization server that has forgotten a registration shows the person an error on its own page, and sends
/// nothing back to say so. So one a sign-in used and wasn't finished with isn't used by the next, which registers
/// again.
#[derive(Default)]
pub(super) struct InDoubt {
    by_server: Mutex<HashMap<ToolServerId, Registration>>,
}

impl InDoubt {
    pub(super) fn used(&self, id: &ToolServerId, registration: &Registration) {
        self.by_server.lock().insert(id.clone(), registration.clone());
    }

    pub(super) fn holds(&self, id: &ToolServerId, registration: &Registration) -> bool {
        self.by_server.lock().get(id) == Some(registration)
    }

    pub(super) fn settled(&self, id: &ToolServerId) {
        self.by_server.lock().remove(id);
    }
}
