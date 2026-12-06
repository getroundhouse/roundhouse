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
        Err(LinkError::Missing(field) | LinkError::Invalid(field)) => {
            ParsedInput::Invalid(format!("This pairing link’s {field} is missing or incomplete."))
        }
    }
}

/// Where a link's hub is, for a person: the start of its key and its relay's host.
pub(super) fn where_it_is(link: &PairingLink) -> String {
    client_dial::where_it_is(&link.hub_key, link.relay.as_deref()).join(" · ")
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
        ClientError::NoKey(detail) => (format!("Couldn’t pair with {hub}: {detail}"), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "roundhouse://pair?v=1&name=Mac%20Studio&key=abababababababababababababababababababababababababababababababab&code=c0de";

    #[spec_link::spec(
        "sidebar/hub-switcher.md",
        "connect-another-hub-adds-a-hub-on-another-machine-from-the-pairing-link-that-pair-a-device-made-there"
    )]
    #[test]
    fn parse_input_distinguishes_empty_invalid_and_valid_links() {
        assert_eq!(parse_input("   "), ParsedInput::Empty);
        assert!(matches!(parse_input("https://example.com"), ParsedInput::Invalid(_)));
        let ParsedInput::Valid(parsed) = parse_input(LINK) else { panic!("expected valid link") };
        assert_eq!(parsed.hub_name, "Mac Studio");
        let keyless = LINK.replace("&key=abababababababababababababababababababababababababababababababab", "");
        assert!(matches!(parse_input(&keyless), ParsedInput::Invalid(why) if why.contains("hub key")));
    }

    #[spec_link::spec("sidebar/hub-switcher.md", "when-connecting-fails-the-dialog-says-why-and-stays-open")]
    #[test]
    fn unreachable_errors_keep_the_link_while_unauthorized_asks_for_a_new_one() {
        let link = PairingLink::parse(LINK).unwrap();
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
