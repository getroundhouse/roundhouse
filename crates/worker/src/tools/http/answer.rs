use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{Either, Full};
use hyper::body::Bytes;
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::{Response, StatusCode};

use super::super::proxy::PassedOn;

pub(super) type Events = UnsyncBoxBody<Bytes, sse_stream::EncodeError>;
pub(in super::super) type AnswerBody = Either<Full<Bytes>, Either<PassedOn, Events>>;

pub(super) fn empty(status: StatusCode) -> Response<AnswerBody> {
    let mut response = Response::new(Either::Left(Full::default()));
    *response.status_mut() = status;
    response
}

pub(in super::super) fn whole(status: StatusCode, content_type: HeaderValue, body: String) -> Response<AnswerBody> {
    let mut response = Response::new(Either::Left(Full::new(Bytes::from(body))));
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, content_type);
    response
}
