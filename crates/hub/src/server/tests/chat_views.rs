use protocol::client::chat_view::{ChatViewsClient, PromptRefusal, PromptState, PromptView, Saved, Timing};
use protocol::model::Seq;
use protocol::prompt::{ModelSelection, Prompt};
use rrpc::{Error, Update};
use tokio::time::timeout;

use super::{WAIT, application_session, revocable_service};
use crate::hub::tests::hub_in;

#[tokio::test]
async fn a_chats_view_follows_what_its_sent_until_the_client_is_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let chat = hub.session_get("s".into()).await.unwrap();
    let client = hub.updates.clients.connection();
    let (service, revoke) = revocable_service(hub, &client);
    let session = application_session(service, None);
    let api = ChatViewsClient::new(session.client());
    assert_eq!(api.view("nowhere".into()).snapshot().await, Err(Error::Expired));
    let mut watch = api.view("s".into()).watch().await.unwrap();
    assert_eq!(watch.initial.prompts, []);

    let prompt = Prompt::new("Fix it").with_selection(ModelSelection::execution(&chat));
    let saved = api.submit("s".into(), "a".into(), prompt, Timing::Now).await.unwrap();
    assert_eq!(saved, Ok(Saved::Sent { logged: Seq::FIRST }));
    let view = timeout(WAIT, async {
        loop {
            if let Update::Value(view) | Update::Replace(view) = watch.next().await.unwrap()
                && !view.prompts.is_empty()
            {
                break view;
            }
        }
    });
    let sent = PromptView::Sent { id: "a".into(), logged: Seq::FIRST, state: PromptState::Pending };
    assert_eq!(view.await.unwrap().prompts, [sent]);
    let refused = api.send_now("s".into(), "never queued".into()).await.unwrap();
    assert_eq!(refused, Err(PromptRefusal::Missing));

    revoke.send_replace(true);
    let ended = timeout(WAIT, async {
        loop {
            if let Err(e) = watch.next().await {
                break e;
            }
        }
    });
    assert_eq!(ended.await.unwrap(), Error::Unauthorized);
    assert_eq!(api.stop("s".into()).await, Err(Error::Unauthorized));
}
