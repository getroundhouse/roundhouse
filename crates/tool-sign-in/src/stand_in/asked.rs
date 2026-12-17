use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use http::HeaderMap;
use url::form_urlencoded;

#[derive(Clone, Debug)]
pub struct Asked {
    /// Such as `POST /token`, with no query.
    pub line: String,
    pub headers: HeaderMap,
    pub body: String,
}

impl Asked {
    pub(super) fn client_id(&self) -> Option<String> {
        if let Some(id) = self.form("client_id") {
            return Some(id);
        }
        let header = self.headers.get(http::header::AUTHORIZATION)?.to_str().ok()?;
        let decoded = BASE64_STANDARD.decode(header.strip_prefix("Basic ")?).ok()?;
        let (id, _) = std::str::from_utf8(&decoded).ok()?.split_once(':')?;
        Some(id.to_owned())
    }

    pub fn form(&self, name: &str) -> Option<String> {
        form_urlencoded::parse(self.body.as_bytes()).find(|(said, _)| said == name).map(|(_, value)| value.into_owned())
    }
}
