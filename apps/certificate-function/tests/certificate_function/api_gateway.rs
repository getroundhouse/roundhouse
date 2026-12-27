use certificate_function::{AuthorityError, respond};
use lambda_http::http::StatusCode;
use lambda_http::request::RequestContext;
use lambda_http::{Body, Request, RequestExt as _, Response};
use public_address::{Answer, Refusal, SignedRequest};
use serde_json::json;

use crate::stand_ins::{Hub, NOW, ON_WITHOUT_A_CERTIFICATE, function, on};

/// A request as API Gateway passes it on.
fn passed_on(body: String) -> Request {
    let context = json!({"http": {"method": "POST", "sourceIp": "192.0.2.1"}, "timeEpoch": 0});
    Request::new(Body::Text(body))
        .with_request_context(RequestContext::ApiGatewayV2(serde_json::from_value(context).unwrap()))
}

fn signed(request: &SignedRequest) -> Request {
    passed_on(serde_json::to_string(request).unwrap())
}

fn read(response: &Response<Body>) -> (StatusCode, Option<Answer>) {
    (response.status(), serde_json::from_slice(response.body()).ok())
}

#[tokio::test]
async fn a_hub_reads_the_answer_from_the_body() {
    let function = function();
    let hub = Hub::new(1);

    let answered = respond(&function, signed(&hub.signed(ON_WITHOUT_A_CERTIFICATE)), NOW).await;
    let refused = respond(&function, passed_on("{}".to_owned()), NOW).await;

    assert_eq!(read(&answered), (StatusCode::OK, Some(Answer::Done { certificate: None })));
    assert_eq!(read(&refused), (StatusCode::FORBIDDEN, Some(Answer::Refused { why: Refusal::Unreadable })));
}

#[tokio::test]
async fn a_failure_says_nothing_of_why() {
    let function = function();
    *function.authority.refuses.lock() = Some(AuthorityError::Failed(anyhow::anyhow!("a secret")));

    let failed = respond(&function, signed(&Hub::new(1).signed(on(b"request"))), NOW).await;

    assert_eq!(read(&failed), (StatusCode::INTERNAL_SERVER_ERROR, None));
    assert!(failed.body().is_empty());
}
