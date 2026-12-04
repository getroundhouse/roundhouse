use protocol::client::github_apps::{GithubAppManifest, GithubAppManifestWrite};
use protocol::client::{ApiError, ErrorCode};
use serde_json::json;

const LONGEST_NAME: usize = 34;

const HOMEPAGE: &str = "https://getroundhouse.dev";

const PERMISSIONS: [(&str, &str); 8] = [
    ("metadata", "read"),
    ("contents", "write"),
    ("pull_requests", "write"),
    // GitHub keeps a pull request's conversation on an issue.
    ("issues", "write"),
    // Without it, GitHub refuses a push that changes `.github/workflows/`.
    ("workflows", "write"),
    ("actions", "read"),
    ("checks", "read"),
    ("statuses", "read"),
];

/// No webhook, since the hub asks GitHub rather than being told. Private, so only the account or organization it's made
/// under can install it, and the person makes one under each.
pub fn manifest(asked: &GithubAppManifestWrite) -> Result<GithubAppManifest, ApiError> {
    let GithubAppManifestWrite { name, redirect_url } = asked;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
        let message = format!("an app's name has to be from 1 to {LONGEST_NAME} characters long");
        return Err(ApiError::new(ErrorCode::InvalidRequest, message));
    }
    let address = redirect_url.parse::<http::Uri>().ok();
    if !address
        .is_some_and(|address| matches!(address.scheme_str(), Some("http" | "https")) && address.host().is_some())
    {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "where GitHub sends the person back isn't an address"));
    }
    let permissions: serde_json::Map<_, _> =
        PERMISSIONS.into_iter().map(|(permission, access)| (permission.to_string(), json!(access))).collect();
    let manifest = json!({
        "name": name,
        "url": HOMEPAGE,
        "description": "Agents in Roundhouse act as this app, with what it may do, rather than as you.",
        "redirect_url": redirect_url,
        "public": false,
        // GitHub's docs give a webhook's `url` as required, so it's one kept for examples, which nothing is sent to
        // while it's off. Untried on GitHub.
        "hook_attributes": {"url": "https://example.com/unused", "active": false},
        "default_permissions": permissions,
        "default_events": [],
    });
    Ok(GithubAppManifest { manifest })
}
