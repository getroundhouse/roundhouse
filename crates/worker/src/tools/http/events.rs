use std::time::Duration;

use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, Either, StreamBody};
use hyper::Response;
use hyper::body::{Bytes, Frame};
use hyper::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use rmcp::model::{
    GetMeta, RequestId, ServerJsonRpcMessage, ServerNotification, ServerResult, SubscriptionFilter,
    SubscriptionsAcknowledgedNotification, SubscriptionsAcknowledgedNotificationParams,
    SubscriptionsListenRequestParams, SubscriptionsListenResult, ToolListChangedNotification,
};
use serde_json::Value;
use sse_stream::Sse;

use super::{AnswerBody, empty};
use crate::tools::changes::Changes;

/// A quiet stream still writes often enough to notice a client that went away during a hub restart.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);

pub(super) struct Subscription {
    id: RequestId,
    accepted: SubscriptionFilter,
}

impl Subscription {
    pub(super) fn read(id: &Value, params: Value) -> serde_json::Result<Self> {
        let id = serde_json::from_value(id.clone())?;
        let params: SubscriptionsListenRequestParams = serde_json::from_value(params)?;
        let supported = SubscriptionFilter::builder().tools_list_changed().build();
        Ok(Self { id, accepted: params.notifications.intersection(&supported) })
    }
}

fn notification(mut message: ServerNotification, id: &RequestId) -> serde_json::Result<String> {
    message.get_meta_mut().set_subscription_id(id.clone());
    serde_json::to_string(&ServerJsonRpcMessage::notification(message))
}

struct Messages {
    opening: Vec<String>,
    changed: Option<String>,
}

impl Messages {
    fn new(Subscription { id, accepted }: Subscription) -> serde_json::Result<Self> {
        let requested = accepted.tools_list_changed == Some(true);
        let params = SubscriptionsAcknowledgedNotificationParams::new(accepted);
        let ack = SubscriptionsAcknowledgedNotification::new(params);
        let first = notification(ServerNotification::SubscriptionsAcknowledgedNotification(ack), &id)?;
        if requested {
            let change = ServerNotification::ToolListChangedNotification(ToolListChangedNotification::default());
            Ok(Self { opening: vec![first], changed: Some(notification(change, &id)?) })
        } else {
            let result = ServerResult::SubscriptionsListenResult(SubscriptionsListenResult::complete(id.clone()));
            let end = serde_json::to_string(&ServerJsonRpcMessage::response(result, id))?;
            Ok(Self { opening: vec![first, end], changed: None })
        }
    }
}

pub(super) fn stream(changes: Changes, subscription: Subscription) -> Response<AnswerBody> {
    let Ok(messages) = Messages::new(subscription) else { return empty(hyper::StatusCode::INTERNAL_SERVER_ERROR) };
    let opening = stream::iter(messages.opening).map(|message| Sse::default().data(message).encode());
    // Poll directly from the HTTP body. Dropping it releases the subscription, even during a hub restart.
    let events = stream::unfold((changes, messages.changed), |(mut changes, message)| async move {
        let data = message.as_ref()?;
        let event = match tokio::time::timeout(HEARTBEAT_INTERVAL, changes.next()).await {
            Ok(Some(())) => Sse::default().data(data.clone()).encode(),
            Ok(None) => return None,
            Err(_) => Ok(Bytes::from_static(b":\n\n")),
        };
        Some((event, (changes, message)))
    });
    let frames = opening.chain(events).map(|event| event.map(Frame::data));
    let body = StreamBody::new(frames).boxed_unsync();
    let mut response = Response::new(Either::Right(Either::Right(body)));
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
