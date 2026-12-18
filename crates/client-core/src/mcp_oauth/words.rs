use protocol::client::mcp_oauth::Problem;

pub const REJECTED_CLIENT: &str =
    "The service rejected this client. Check the client ID and secret in the application’s settings.";
pub const SERVERS_CHANGED: &str = "The servers using this client changed. Confirm the replacement again.";

pub fn busy(port: u16) -> String {
    format!("Port {port} is busy. Try again when it’s free so the redirect URI matches your registration.")
}

pub fn problem(why: Problem) -> &'static str {
    match why {
        Problem::Changed => "The server or OAuth client changed. Reopen its settings and review the changes.",
        Problem::CheckClient => "Check the client ID and whether the application requires a client secret.",
        Problem::CheckServer => "Check the server name and URL, then try again.",
        Problem::CheckName => "Enter a client name of up to 200 bytes without control characters.",
        Problem::CheckSecret => "Check the client secret and enter it again.",
        Problem::MissingSecret => "The saved client secret is missing. Replace it in OAuth clients, then try again.",
        Problem::ReviewIssuer => {
            "The OAuth issuer changed or couldn’t be verified. Open OAuth settings to check it again."
        }
        Problem::ReviewPermissions => "Review this server’s permissions in OAuth settings and try again.",
        Problem::StartAgain => "Sign-in failed. Start sign-in again.",
        Problem::ProjectMissing => "The hub no longer has this project.",
    }
}

pub fn refusal(draft: &super::Draft, code: &str) -> String {
    let settings = &draft.settings;
    let service = super::provider(&settings.issuer);
    let name = &draft.target.name;
    match code {
        "invalid_scope" => {
            if settings.selected.is_empty() {
                format!(
                    "{service} rejected the default permissions. Check its documentation and add a scope for {name}."
                )
            } else if settings.selected.iter().any(|id| !settings.required.contains(id)) {
                format!("{service} rejected this set of permissions. Edit {name} permissions and try again.")
            } else {
                format!(
                    "{service} rejected the required permissions. Check the app’s registration or contact your administrator."
                )
            }
        }
        "access_denied" => "Access wasn’t granted. Check the account in your browser when you try again.".into(),
        "invalid_client" => REJECTED_CLIENT.into(),
        "unauthorized_client" => format!(
            "{service} doesn’t allow this client to sign in this way. Check the app’s registration or choose another client."
        ),
        "invalid_grant" => format!("{service} couldn’t accept the approval. Start sign-in again to get a new code."),
        "invalid_request" => {
            format!("{service} rejected the sign-in request. Check the client and redirect URI, then try again.")
        }
        "unsupported_response_type" | "unsupported_grant_type" => format!(
            "{service} doesn’t support this sign-in method. Check whether the app allows the authorization code flow."
        ),
        "server_error" | "temporarily_unavailable" => format!("{service} couldn’t complete sign-in. Try again later."),
        _ if protocol::client::mcp_oauth::error_identifier(code) => {
            format!("{service} returned “{code}”. Look up this error code in {service}’s documentation.")
        }
        _ => problem(Problem::StartAgain).into(),
    }
}
