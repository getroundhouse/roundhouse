use std::sync::Arc;

use tool_sign_in::ToolSignIn;

use super::check_calls::Checks;
use super::in_doubt::InDoubt;
use super::renewing::Renewing;
use super::saves::Saves;
use super::waiting::Waiting;

pub(in super::super) struct ToolSignIns {
    pub(super) client: Arc<ToolSignIn>,
    pub(super) waiting: Waiting,
    pub(super) renewing: Renewing,
    pub(super) in_doubt: InDoubt,
    pub(super) checks: Checks,
    pub(super) saves: Saves,
}

impl ToolSignIns {
    pub(in super::super) fn new(client: Arc<ToolSignIn>) -> Self {
        Self {
            client,
            waiting: Waiting::default(),
            renewing: Renewing::default(),
            in_doubt: InDoubt::default(),
            checks: Checks::default(),
            saves: Saves::default(),
        }
    }
}
