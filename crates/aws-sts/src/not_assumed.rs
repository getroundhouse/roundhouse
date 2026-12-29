use hyper::StatusCode;

/// None has the token in it, since each is shown to a person or an agent.
#[derive(thiserror::Error, Debug)]
pub enum NotAssumed {
    #[error("Couldn’t reach AWS at {host}: {why}")]
    Unreachable { host: String, why: String },
    #[error("AWS refused {role} ({code}): {}", with_advice(code, message))]
    Refused { role: String, code: String, message: String },
    #[error("AWS answered with {0}, and no credentials.")]
    Unreadable(StatusCode),
}

impl NotAssumed {
    /// Why AWS refused the role, if it did, for someone who can see which role that is.
    pub fn refusal(&self) -> Option<&str> {
        let Self::Refused { code, message, .. } = self else { return None };
        Some(advice(code, message).unwrap_or(message))
    }
}

/// What to change in the AWS account, where AWS gives several mistakes the same answer.
fn advice(code: &str, message: &str) -> Option<&'static str> {
    match code {
        "AccessDenied" => Some(
            "The role has to exist, and its trust policy has to name this project and allow both \
             sts:AssumeRoleWithWebIdentity and sts:TagSession.",
        ),
        "InvalidIdentityToken" if message.contains("could not be validated") => Some(
            "Its account needs an identity provider for this hub’s public address, with sts.amazonaws.com as an \
             audience.",
        ),
        _ => None,
    }
}

fn with_advice(code: &str, message: &str) -> String {
    match advice(code, message) {
        Some(advice) => format!("{}. {advice}", message.trim_end_matches('.')),
        None => message.to_owned(),
    }
}
