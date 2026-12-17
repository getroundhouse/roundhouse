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
        Problem::StartAgain => "This sign-in has ended. Start sign-in again.",
        Problem::ProjectMissing => "The hub no longer has this project.",
    }
}
