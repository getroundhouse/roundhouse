//! Parsing a typed pairing link for instant preview, and explaining why pairing couldn't finish.

use client_core::ClientError;
use protocol::pairing::{LinkError, PairingLink};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ParsedInput {
    Empty,
    Valid(PairingLink),
    Invalid(String),
}

pub(super) fn parse_input(raw: &str) -> ParsedInput {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedInput::Empty;
    }
    match PairingLink::parse(trimmed) {
        Ok(link) => ParsedInput::Valid(link),
        Err(LinkError::Newer(version)) => ParsedInput::Invalid(format!(
            "This pairing link is from a newer version of Roundhouse (link version {version}). Update this app to use \
             it."
        )),
        Err(LinkError::NotALink) => ParsedInput::Invalid("Paste a roundhouse://pair?… link.".to_string()),
        Err(LinkError::Missing("hub key")) => ParsedInput::Invalid(
            "This link is from a hub that can’t pair by key. Update Roundhouse on that machine, then make a new link."
                .to_string(),
        ),
        Err(LinkError::Missing(field) | LinkError::Invalid(field)) => {
            ParsedInput::Invalid(format!("This pairing link’s {field} is missing or incomplete."))
        }
    }
}

/// What a pairing link says of where its hub is, for a person: the start of its key, which is what the app dials it by, and its
/// relay's host.
pub(super) fn where_it_is(link: &PairingLink) -> String {
    let key = format!("{}…", link.hub_key.get(..8).unwrap_or(&link.hub_key));
    let relay =
        link.relay.as_deref().and_then(|relay| relay.split("://").nth(1)).map(|rest| rest.trim_end_matches('/'));
    [Some(key.as_str()), relay].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Returns `(message, select_field_for_replacement)` for an unsuccessful `client_dial::pair` attempt.
pub(super) fn connect_failure(link: &PairingLink, error: &ClientError) -> (String, bool) {
    let hub = &link.hub_name;
    match error {
        ClientError::Io(_) | ClientError::Disconnected => (
            format!(
                "Couldn’t reach {hub}. Check that it’s awake and that both machines have the internet, then try again."
            ),
            false,
        ),
        ClientError::Api(_) if error.is_unauthorized() => (
            format!("That pairing link has expired or was already used. Create a new link on {hub} and paste it here."),
            true,
        ),
        ClientError::Api(api) => (format!("Couldn’t connect to {hub}: {}", api.message), false),
        ClientError::Unexpected(detail) => (format!("Couldn’t connect to {hub}: {detail}"), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a hub of a build that paired over TLS writes: no key.
    const LINK: &str = "roundhouse://pair?v=1&name=Mac%20Studio&fp=q3B0ZWxsZXJzLWZpbmdlcnByaW50LXNoYTI1Ni1oYXN&code=c0de&host=100.64.0.7:7867";

    #[test]
    fn parse_input_distinguishes_empty_invalid_and_valid_links() {
        assert_eq!(parse_input("   "), ParsedInput::Empty);
        assert!(matches!(parse_input("https://example.com"), ParsedInput::Invalid(_)));
        let key = "ab".repeat(32);
        let valid = format!("{LINK}&key={key}");
        let ParsedInput::Valid(parsed) = parse_input(&valid) else { panic!("expected valid link") };
        assert_eq!(parsed.hub_name, "Mac Studio");
        // A hub of a build before pairing by key writes none, and can only be paired with over TLS, which this app doesn't.
        assert!(matches!(parse_input(LINK), ParsedInput::Invalid(why) if why.contains("can’t pair by key")));
    }

    #[test]
    fn unreachable_errors_keep_the_link_while_unauthorized_asks_for_a_new_one() {
        let link = PairingLink::parse(&format!("{LINK}&key={}", "ab".repeat(32))).unwrap();
        let unreachable = ClientError::Io(std::io::ErrorKind::ConnectionRefused.into());
        let (msg, replace) = connect_failure(&link, &unreachable);
        assert!(!replace);
        assert!(msg.contains("Check that it’s awake"), "{msg}");

        let used =
            ClientError::Api(protocol::client::ApiError::new(protocol::client::ErrorCode::Unauthorized, "expired"));
        let (msg, replace) = connect_failure(&link, &used);
        assert!(replace);
        assert!(msg.contains("expired or was already used"), "{msg}");
    }
}
