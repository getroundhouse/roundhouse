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
    pub fn form(&self, name: &str) -> Option<String> {
        form_urlencoded::parse(self.body.as_bytes()).find(|(said, _)| said == name).map(|(_, value)| value.into_owned())
    }
}
