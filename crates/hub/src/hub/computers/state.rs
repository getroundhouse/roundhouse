use std::sync::Arc;

use super::kept::Commands;
use super::offers::Offers;

#[derive(Default)]
pub(in crate::hub) struct Computers {
    pub(super) offers: Arc<Offers>,
    pub(super) commands: Arc<Commands>,
}
