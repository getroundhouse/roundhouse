use http::Uri;
use http::uri::Scheme;
use serde::{Deserialize, Serialize};

use super::ToolServerUrl;

/// All of a URL but its query, which only says what's asked of the server, such as which of its tools to have.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct ToolServerPlace(String);

impl ToolServerPlace {
    /// The scheme and the host are read in any case, and a port that's the scheme's default is as none. Any other
    /// difference, such as a slash at the path's end, makes it another server. A URL that isn't one, which only a hub
    /// whose rule differs could have kept, is its own place.
    pub(super) fn of(url: &ToolServerUrl) -> Self {
        let place = url.as_str().parse::<Uri>().ok().and_then(|uri| place(&uri));
        Self(place.unwrap_or_else(|| url.as_str().to_owned()))
    }
}

fn place(uri: &Uri) -> Option<String> {
    let scheme = uri.scheme()?;
    let host = uri.host()?.to_ascii_lowercase();
    let port = uri.port_u16().or_else(|| own_port(scheme))?;
    Some(format!("{scheme}://{host}:{port}{}", uri.path()))
}

fn own_port(scheme: &Scheme) -> Option<u16> {
    match scheme.as_str() {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    }
}
