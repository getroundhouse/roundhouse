use std::time::{Duration, SystemTime};

use data_encoding::BASE64URL_NOPAD;
use protocol::model::{ProjectId, WorkloadToken, WorkspaceId};
use serde::Serialize;

use super::NotIssued;
use super::signing_key::{ALGORITHM, SigningKey};

/// Long enough to exchange it once. The hub signs another for each exchange.
const GOOD_FOR: Duration = Duration::from_mins(5);

/// The most AWS gives a session, whatever the request for it or the role allows.
const SESSION: Duration = Duration::from_hours(1);

/// What AWS names itself in the tokens it takes.
const AWS: &str = "sts.amazonaws.com";

/// Whose token it is, and the one role AWS exchanges it for.
pub struct ForAws<'a> {
    pub project: &'a ProjectId,
    pub workspace: &'a WorkspaceId,
    /// The role's ARN.
    pub role: &'a str,
}

#[derive(Serialize)]
struct Header<'a> {
    alg: &'static str,
    kid: &'a str,
    typ: &'static str,
}

/// Roles people have made match the subject, so its form can't change.
#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    sub: String,
    aud: &'static str,
    iat: u64,
    exp: u64,
    workspace_id: &'a WorkspaceId,
    #[serde(rename = "https://aws.amazon.com/roles")]
    roles: [&'a str; 1],
    #[serde(rename = "https://aws.amazon.com/role_session_name")]
    session_name: String,
    #[serde(rename = "https://aws.amazon.com/session_duration")]
    session_seconds: u64,
    #[serde(rename = "https://aws.amazon.com/tags")]
    tags: Tags<'a>,
}

/// `CloudTrail` records these, and IAM policies can match them.
#[derive(Serialize)]
struct Tags<'a> {
    principal_tags: PrincipalTags<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct PrincipalTags<'a> {
    roundhouse_project: [&'a ProjectId; 1],
    roundhouse_workspace: [&'a WorkspaceId; 1],
}

pub(super) fn signed(issuer: &str, key: &SigningKey, asked: &ForAws<'_>) -> Result<WorkloadToken, NotIssued> {
    let ForAws { project, workspace, role } = *asked;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let claims = Claims {
        iss: issuer,
        sub: format!("project:{project}"),
        aud: AWS,
        iat: now.as_secs(),
        exp: (now + GOOD_FOR).as_secs(),
        workspace_id: workspace,
        roles: [role],
        session_name: format!("roundhouse-{workspace}"),
        session_seconds: SESSION.as_secs(),
        tags: Tags {
            principal_tags: PrincipalTags { roundhouse_project: [project], roundhouse_workspace: [workspace] },
        },
    };
    let header = Header { alg: ALGORITHM, kid: &key.public().kid, typ: "JWT" };
    let signed = format!("{}.{}", part(&header)?, part(&claims)?);
    let signature = BASE64URL_NOPAD.encode(&key.sign(&signed)?);
    Ok(WorkloadToken::new(format!("{signed}.{signature}")))
}

fn part(of: &impl Serialize) -> serde_json::Result<String> {
    Ok(BASE64URL_NOPAD.encode(&serde_json::to_vec(of)?))
}
