use tool_server_http::{Names, Tls};

use crate::ClientId;

/// Roundhouse's `client_id` for every authorization server that takes client documents, so it can't move while a
/// sign-in made with it lasts.
pub const CLIENT_DOCUMENT: &str = "https://getroundhouse.dev/oauth/client.json";

pub struct ToolSignIn {
    pub(crate) document: ClientId,
    pub(crate) names: Names,
    pub(crate) tls: Tls,
}

impl ToolSignIn {
    /// `document` is [`CLIENT_DOCUMENT`] but in a test.
    pub fn new(document: impl Into<String>) -> Self {
        Self { document: ClientId::of_document(document), names: Names::System, tls: Tls::default() }
    }

    /// Blocks external DNS lookups while still allowing literal IP addresses such as a loopback stand-in.
    #[cfg(any(test, feature = "testing"))]
    pub fn offline(document: impl Into<String>) -> Self {
        Self {
            document: ClientId::of_document(document),
            names: Names::Fixed(std::collections::HashMap::new()),
            tls: Tls::default(),
        }
    }
}
