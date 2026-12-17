use protocol::client::ErrorCode;
use protocol::client::attachments::{Attachments, Location};
use protocol::model::{AttachmentId, SessionId};
use rrpc::{Context, Error, HandlerResult};

use super::rpc::Service;

impl Attachments for Service {
    async fn location(&self, cx: Context, chat: SessionId, id: AttachmentId) -> HandlerResult<Location> {
        let answer = self.read_until(cx.deadline(), self.hub.attachment_path(chat, id)).await?;
        cx.reply(match answer {
            Ok(Some(path)) => Location::Placed(path),
            Ok(None) => Location::NotPlaced,
            Err(e) if e.code == ErrorCode::NotFound => Location::NotFound,
            Err(_) => return Err(Error::Internal),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use logging::testing::Logs;
    use protocol::attachment::{Attachment, MediaType};
    use protocol::capability::settings::Settings;
    use protocol::client::v7::ClientToHub;
    use protocol::model::AgentKind;

    use super::*;
    use crate::hub::tests::hub_with_worktree;
    use crate::server::tests::{WAIT, revocable_service};
    use crate::store::AddedBy;

    #[tokio::test]
    async fn a_location_belongs_to_one_chat_and_requires_a_listed_device() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_with_worktree(dir.path());
        let chat = SessionId::from("s");
        let other = hub.session_create("w".into(), AgentKind::Claude, Settings::default(), None).await.unwrap().id;
        let file =
            Attachment { id: "log".into(), name: "build.log".into(), media_type: MediaType::Text, size_bytes: 3 };
        let path = "/w/.context/attachments/build (2).log";
        hub.store().add_attachment(&chat, &file, AddedBy::Client).unwrap();
        hub.store().set_attachment_placed_at(&chat, &file.id, path).unwrap();
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &client);
        let method = ClientToHub::spec().method("Attachments.location").unwrap();
        let read = async |session: &SessionId, deadline| -> rrpc::Result<Location> {
            let bytes = rrpc::encode((session, &file.id))?;
            let cx = Context::incoming(method, deadline, None, &bytes, None, false)?;
            let reply = service.location(cx, session.clone(), file.id.clone()).await?.into_reply()?;
            assert_eq!(reply.revision, None);
            Ok(reply.value)
        };
        let until = Instant::now() + WAIT;

        let logs = Logs::capture();
        assert_eq!(read(&other, until).await, Ok(Location::NotFound));
        hub.store().add_attachment(&other, &file, AddedBy::Client).unwrap();
        assert_eq!(read(&other, until).await, Ok(Location::NotPlaced));
        assert_eq!(read(&chat, until).await, Ok(Location::Placed(path.into())));
        assert_eq!(read(&chat, Instant::now()).await, Err(Error::Timeout));

        // A value of the wrong SQLite type fails the read even though the row exists.
        let broken = "UPDATE attachments SET placed_at = CAST(? AS BLOB) WHERE session_id = ?";
        hub.store().holding_writes().execute(broken, [path, other.as_str()]).unwrap();
        assert_eq!(read(&other, until).await, Err(Error::Internal));
        assert!(logs.events().iter().any(|event| event["event"] == "database.failed"));
        assert!(!logs.text().contains(path));

        revoke.send_replace(true);
        assert_eq!(read(&chat, until).await, Err(Error::Unauthorized));
    }
}
