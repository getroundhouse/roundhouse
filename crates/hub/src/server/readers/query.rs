use protocol::client::reader::Document;
use rrpc::{Context, Error, HandlerResult};

use super::super::lists::failure;
use super::super::rpc::Service;
use crate::store::{ReaderError, Store};

pub(super) fn failed(error: &ReaderError) -> Error {
    match error {
        ReaderError::Missing => Error::Expired,
        ReaderError::Changed | ReaderError::Invalid => Error::Conflict,
        ReaderError::Limit => Error::TooLarge,
        ReaderError::Incomplete => Error::Unavailable,
        ReaderError::Database(_) | ReaderError::Encoding(_) => Error::Internal,
    }
}

impl Service {
    pub(in crate::server) async fn reader_query<T: Send + 'static>(
        &self,
        cx: Context,
        mut document: Document,
        read: impl FnOnce(&Store, Document) -> Result<T, ReaderError> + Send + 'static,
    ) -> HandlerResult<T> {
        let value = self
            .scan_until(cx.deadline(), |_| async {
                self.resolve_child(&mut document).await?;
                self.hub
                    .blocking(move |store| Ok(read(store, document)))
                    .await
                    .map_err(|e| failure(e.code))?
                    .map_err(|e| failed(&e))
            })
            .await?;
        cx.reply(value)
    }
}
