use serde_json::{Value, json};

use super::NO_SECRET;
use crate::RedirectUri;

/// The document at [`CLIENT_DOCUMENT`](crate::CLIENT_DOCUMENT) says the same, as a test checks.
pub(crate) fn client_metadata(redirects: &[RedirectUri]) -> Value {
    let redirects: Vec<_> = redirects.iter().map(RedirectUri::as_str).collect();
    json!({
        "client_name": "Roundhouse",
        "client_uri": "https://getroundhouse.dev",
        "logo_uri": "https://getroundhouse.dev/assets/apple-touch-icon.png",
        "application_type": "native",
        "redirect_uris": redirects,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": NO_SECRET,
    })
}
