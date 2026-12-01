use serde_json::json;
use waiting::Gate;

use super::MADE_UP_APP_KEY;

/// `Never` takes the request and holds the connection open, and `After` answers once the gate has been opened.
#[derive(Clone)]
pub enum Answer {
    With { status: u16, headers: Vec<(&'static str, &'static str)>, body: String },
    Never,
    After(Gate, Box<Answer>),
}

impl Answer {
    /// No name or public email. `ends` is when its token ends, such as `2027-02-11 08:00:00 UTC`.
    pub fn user(id: u64, login: &str, ends: Option<&'static str>) -> Self {
        let headers = ends.map(|ends| ("github-authentication-token-expiration", ends)).into_iter().collect();
        Answer::With { status: 200, headers, body: Self::profile(id, login, None, None) }
    }

    /// A token that doesn't end. `None` is `null`.
    pub fn user_with_profile(id: u64, login: &str, name: Option<&str>, email: Option<&str>) -> Self {
        Answer::With { status: 200, headers: Vec::new(), body: Self::profile(id, login, name, email) }
    }

    fn profile(id: u64, login: &str, name: Option<&str>, email: Option<&str>) -> String {
        json!({"login": login, "id": id, "type": "User", "name": name, "email": email}).to_string()
    }

    pub fn status(status: u16, headers: Vec<(&'static str, &'static str)>) -> Self {
        Answer::With { status, headers, body: r#"{"message":"made up"}"#.to_string() }
    }

    /// The answer to a start of GitHub's device flow, with `WDJB-MJHT` for the person to type at
    /// `https://github.com/login/device`.
    pub fn code(device: &str, expires_in: u64, interval: u64) -> Self {
        let body = json!({
            "device_code": device,
            "user_code": "WDJB-MJHT",
            "verification_uri": "https://github.com/login/device",
            "expires_in": expires_in,
            "interval": interval,
        });
        Self::json(&body)
    }

    /// `token` lasts 8 hours and `refresh` about 181 days, as GitHub grants a sign-in.
    pub fn granted(token: &str, refresh: &str) -> Self {
        let body = json!({
            "access_token": token,
            "token_type": "bearer",
            "scope": "gist,project,read:org,repo,user:email,workflow,write:packages",
            "expires_in": 28_800,
            "refresh_token": refresh,
            "refresh_token_expires_in": 15_638_400,
        });
        Self::json(&body)
    }

    pub fn device_flow_error(error: &str) -> Self {
        let body = json!({"error": error, "error_description": "Made up.", "error_uri": "https://docs"});
        Self::json(&body)
    }

    pub fn slow_down(interval: Option<u64>) -> Self {
        let mut body = json!({"error": "slow_down", "error_description": "Too many requests."});
        if let Some(interval) = interval {
            body["interval"] = interval.into();
        }
        Self::json(&body)
    }

    /// `owner` is an organization's number and name. The key is [`MADE_UP_APP_KEY`], beside secrets the hub doesn't
    /// keep.
    pub fn app_made(id: u64, slug: &str, owner: (u64, &str)) -> Self {
        let (owner_id, owner) = owner;
        let body = json!({
            "id": id,
            "slug": slug,
            "name": format!("{slug}, made up"),
            "owner": {"login": owner, "id": owner_id, "type": "Organization"},
            "client_id": "Iv23made-up",
            "client_secret": "a-made-up-client-secret",
            "webhook_secret": null,
            "pem": MADE_UP_APP_KEY,
        });
        Answer::With { status: 201, headers: Vec::new(), body: body.to_string() }
    }

    pub fn app_said(id: u64, slug: &str, name: &str, owner: (u64, &str)) -> Self {
        let (owner_id, owner) = owner;
        let owner = json!({"login": owner, "id": owner_id, "type": "Organization"});
        Self::json(&json!({"id": id, "slug": slug, "name": name, "owner": owner}))
    }

    /// Each the installation's number, and the number and name of the organization it's on.
    pub fn installations(installations: &[(u64, u64, &str)]) -> Self {
        let listed: Vec<_> = installations
            .iter()
            .map(|(id, on, name)| json!({"id": id, "account": {"login": name, "id": on, "type": "Organization"}}))
            .collect();
        Self::json(&json!(listed))
    }

    /// `ends` as GitHub writes it, such as `2026-11-16T10:00:00Z`.
    pub fn installation_token(token: &str, ends: &str) -> Self {
        let body = json!({"token": token, "expires_at": ends, "permissions": {"contents": "write"}});
        Answer::With { status: 201, headers: Vec::new(), body: body.to_string() }
    }

    pub fn takes_pushes() -> Self {
        let headers = vec![("content-type", "application/x-git-receive-pack-advertisement")];
        Answer::With { status: 200, headers, body: "001f# service=git-receive-pack\n0000".to_string() }
    }

    pub fn git_says(status: u16, text: &str) -> Self {
        let headers = vec![("content-type", "text/plain; charset=UTF-8")];
        Answer::With { status, headers, body: format!("{text}\n") }
    }

    pub(super) fn json(body: &serde_json::Value) -> Self {
        Answer::With { status: 200, headers: Vec::new(), body: body.to_string() }
    }
}
