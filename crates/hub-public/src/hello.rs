use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderValue};
use hyper::{Method, Request, Response};
use public_address::HubName;

/// It loads nothing and has no scripts.
const PAGE: &str = include_str!("hello.html");
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'";

/// What the hub's public address shows, so a person can see that they've reached it. Anyone can, so it says nothing of
/// the hub that isn't in the address.
pub(crate) fn page(hub: HubName) -> Bytes {
    let name = hub.to_string();
    // Two even lines where there's no room for one.
    let (start, end) = name.split_at(name.len() / 2);
    PAGE.replace("HUB", &format!("{start}<wbr />{end}")).into()
}

pub(crate) fn is_asked_for<B>(request: &Request<B>) -> bool {
    matches!(*request.method(), Method::GET | Method::HEAD) && request.uri().path() == "/"
}

pub(crate) fn shown(page: Bytes) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(page));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reading_the_address_itself_shows_the_page() {
        for (method, path, shows) in [
            (Method::GET, "/", true),
            (Method::HEAD, "/", true),
            (Method::GET, "/?from=settings", true),
            (Method::POST, "/", false),
            (Method::GET, "/favicon.ico", false),
        ] {
            let request = Request::builder().method(&method).uri(path).body(()).unwrap();
            assert_eq!(is_asked_for(&request), shows, "{method} {path}");
        }
    }
}
