use protocol::event::EventBody;
use protocol::event::diagnostic::Report;
use protocol::model::RunId;

use super::super::events::insert_scheduled;
use super::super::{Store, StoreError};
use super::Schedule;

impl Store {
    pub(crate) fn log_diagnostic(&self, chat: &mut Schedule, run: RunId, fact: Report) -> Result<(), StoreError> {
        chat.change(self, |tx, session, now, _| {
            let body = EventBody::Diagnostic { fact: Box::new(fact) };
            insert_scheduled(tx, session, now, Some(run), &body, None).map(drop)
        })
    }
}
