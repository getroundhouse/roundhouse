use tool_server_http::Challenge;

use crate::fetch::Caller;
use crate::messages::{Message, refuses_what_was_asked};
use url::Url;

use crate::Failure;

/// A server may check the version before it asks for a sign-in, so a refusal of what was asked doesn't say that it asks
/// for none. `None` where it answers anyone.
pub(super) async fn as_nobody(calls: &Caller<'_>, server: &Url) -> Result<Option<Challenge>, Failure> {
    let ask = async |message: Message| calls.post_message(server, message.headers, &message.body).await;
    let answer = ask(Message::discover()).await?;
    let answer = if refuses_what_was_asked(answer.status) { ask(Message::initialize()).await? } else { answer };
    if answer.succeeded() {
        return Ok(None);
    }
    match answer.status {
        401 => Ok(Some(Challenge::of(&answer.headers))),
        _ => Err(answer.failure()),
    }
}
