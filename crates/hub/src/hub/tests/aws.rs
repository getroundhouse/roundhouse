use std::path::Path;
use std::sync::Arc;

use aws_sts::Sts;
use connection_iroh::RelayMode;
use http_body_util::Full;
use hub_public::{Issuer, PublicAddress};
use hyper::body::Bytes;
use hyper::{Response, StatusCode};
use tool_server_http::StandIn;

use super::super::Hub;
use super::super::stand_in_workers::{Asked, hub_set_up_with_stand_in_workers};

/// Its public address can be turned on, though nothing keeps it.
pub(in crate::hub) fn hub_that_can_sign_for(dir: &Path, aws: Option<&StandIn>) -> (Arc<Hub>, Arc<Asked>) {
    hub_set_up_with_stand_in_workers(dir, |hub| {
        hub.public_address = Arc::new(PublicAddress::new(Some(RelayMode::Disabled)));
        hub.aws.issuer = Some(Arc::new(Issuer::in_dir(dir)));
        if let Some(aws) = aws {
            hub.aws.sts = Sts::at(format!("http://127.0.0.1:{}/", aws.port).parse().unwrap());
        }
    })
}

/// An AWS that gives each of `answers` in turn.
pub(in crate::hub) async fn aws_answering(answers: Vec<(StatusCode, String)>) -> StandIn {
    let left = parking_lot::Mutex::new(answers.into_iter());
    StandIn::answering(move |_| {
        let (status, body) = left.lock().next().unwrap();
        Response::builder().status(status).body(Full::new(Bytes::from(body))).unwrap()
    })
    .await
}

pub(in crate::hub) fn credentials() -> (StatusCode, String) {
    let given = "<R><Credentials><AccessKeyId>made</AccessKeyId><SecretAccessKey>up</SecretAccessKey>\
                 <SessionToken>t</SessionToken><Expiration>2026-12-28T23:00:23Z</Expiration></Credentials></R>";
    (StatusCode::OK, given.into())
}

pub(in crate::hub) fn refusal(code: &str, message: &str) -> (StatusCode, String) {
    let body = format!("<ErrorResponse><Error><Code>{code}</Code><Message>{message}</Message></Error></ErrorResponse>");
    (StatusCode::BAD_REQUEST, body)
}
