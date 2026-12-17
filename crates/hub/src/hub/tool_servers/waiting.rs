use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::tool_sign_ins::SIGN_IN_WAITS;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ToolSignInId;
use tokio::sync::Mutex as AsyncMutex;
use tool_sign_in::Pending;

use crate::store::later_ms;
use crate::tool_servers::SigningIn;

/// Only the client that started one can have it finished, since only it hears where the person is sent back, so no
/// client is told of one.
#[derive(Default)]
pub(super) struct Waiting {
    by_id: Mutex<HashMap<ToolSignInId, Entry>>,
}

struct Entry {
    sign_in: Arc<WaitingSignIn>,
    until_ms: i64,
}

pub(super) struct WaitingSignIn {
    pub(super) to: SigningIn,
    /// Held while a finish is under way, so a finish sent again is answered with what the first one comes to.
    pub(super) stage: AsyncMutex<Stage>,
}

pub(super) enum Stage {
    Finding,
    OnPage { pending: Box<Pending> },
}

impl Waiting {
    pub(super) fn get(&self, id: &ToolSignInId, now_ms: i64) -> Option<Arc<WaitingSignIn>> {
        let mut by_id = self.by_id.lock();
        forget_late(&mut by_id, now_ms);
        Some(Arc::clone(&by_id.get(id)?.sign_in))
    }

    pub(super) fn begin(&self, id: &ToolSignInId, to: SigningIn, now_ms: i64) -> Result<Arc<WaitingSignIn>, ApiError> {
        let mut by_id = self.by_id.lock();
        forget_late(&mut by_id, now_ms);
        if by_id.contains_key(id) {
            return Err(ApiError::new(ErrorCode::Conflict, "a sign-in to an MCP server with that ID is under way"));
        }
        let sign_in = Arc::new(WaitingSignIn { to, stage: AsyncMutex::new(Stage::Finding) });
        let entry = Entry { sign_in: Arc::clone(&sign_in), until_ms: later_ms(now_ms, SIGN_IN_WAITS) };
        by_id.insert(id.clone(), entry);
        Ok(sign_in)
    }

    pub(super) fn holds(&self, id: &ToolSignInId, sign_in: &Arc<WaitingSignIn>) -> bool {
        self.by_id.lock().get(id).is_some_and(|entry| Arc::ptr_eq(&entry.sign_in, sign_in))
    }

    #[cfg(test)]
    pub(super) fn cancel(&self, id: &ToolSignInId) {
        self.cancel_from(id, None);
    }

    pub(super) fn cancel_from(&self, id: &ToolSignInId, device: Option<&protocol::model::DeviceId>) {
        let mut by_id = self.by_id.lock();
        if by_id.get(id).is_some_and(|e| e.sign_in.to.device() == device) {
            by_id.remove(id);
        }
    }

    pub(super) fn end(&self, id: &ToolSignInId, sign_in: &Arc<WaitingSignIn>) {
        self.by_id.lock().retain(|held, entry| held != id || !Arc::ptr_eq(&entry.sign_in, sign_in));
    }
}

fn forget_late(by_id: &mut HashMap<ToolSignInId, Entry>, now_ms: i64) {
    by_id.retain(|_, entry| entry.until_ms > now_ms);
}
