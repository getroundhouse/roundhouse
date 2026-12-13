use http::header::{HeaderMap, HeaderName, HeaderValue};
use http::{Method, Request, Response, Uri};
use http_body_util::Full;
use hyper::body::Bytes;
use protocol::model::ToolServerUrl;
use protocol::worker::ServerHeader;

use crate::redirect::{MOST_REDIRECTS_WITHIN, Redirect, redirect};

/// The header that says who's asking goes with every request to it, so an agent's call and the hub's check carry the
/// same.
pub struct Server {
    uri: Uri,
    header: Option<(HeaderName, HeaderValue)>,
}

/// The server redirected the request out of its origin, as another request, or too many times, so it wasn't followed.
#[derive(Debug, PartialEq, Eq)]
pub struct Redirected;

impl Server {
    /// `None` for a URL that isn't HTTP's, or a header HTTP can't carry.
    pub fn new(url: &ToolServerUrl, header: Option<&ServerHeader>) -> Option<Self> {
        let uri: Uri = url.as_str().parse().ok()?;
        uri.host()?;
        if !matches!(uri.scheme_str(), Some("http" | "https")) {
            return None;
        }
        let header = match header {
            Some(header) => Some(sent(header)?),
            None => None,
        };
        Some(Self { uri, header })
    }

    pub fn origin(&self) -> Option<String> {
        Some(format!("{}://{}", self.uri.scheme()?, self.uri.authority()?))
    }

    pub fn keyed(&self) -> bool {
        self.header.is_some()
    }

    /// A redirect within its origin that keeps the method and the body is followed, so the request and the header only
    /// ever go to the origin they were given for.
    pub async fn send<B, E, F>(
        &self,
        method: &Method,
        headers: &HeaderMap,
        body: &Bytes,
        mut sending: impl FnMut(Request<Full<Bytes>>) -> F,
    ) -> Result<Result<Response<B>, Redirected>, E>
    where
        F: Future<Output = Result<Response<B>, E>>,
    {
        let mut to = self.uri.clone();
        for _ in 0..=MOST_REDIRECTS_WITHIN {
            let response = sending(self.request(&to, method, headers, body)).await?;
            match redirect(&to, response.status(), response.headers()) {
                Redirect::Not => return Ok(Ok(response)),
                Redirect::Within(within) => to = within,
                Redirect::Elsewhere => break,
            }
        }
        Ok(Err(Redirected))
    }

    fn request(&self, to: &Uri, method: &Method, headers: &HeaderMap, body: &Bytes) -> Request<Full<Bytes>> {
        let mut request = Request::new(Full::new(body.clone()));
        *request.method_mut() = method.clone();
        *request.uri_mut() = to.clone();
        *request.headers_mut() = headers.clone();
        if let Some((name, value)) = &self.header {
            request.headers_mut().insert(name, value.clone());
        }
        request
    }
}

fn sent(header: &ServerHeader) -> Option<(HeaderName, HeaderValue)> {
    let name = HeaderName::from_bytes(header.name.as_str().as_bytes()).ok()?;
    let mut value = HeaderValue::from_str(header.value.as_str()).ok()?;
    value.set_sensitive(true);
    Some((name, value))
}
