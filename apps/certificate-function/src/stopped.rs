use public_address::Refusal;
use tracing::warn;

use crate::AuthorityError;

/// Why a request got no further.
pub(crate) enum Stopped {
    Refused(Refusal),
    Failed(anyhow::Error),
}

impl From<Refusal> for Stopped {
    fn from(why: Refusal) -> Self {
        Self::Refused(why)
    }
}

impl From<anyhow::Error> for Stopped {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<AuthorityError> for Stopped {
    fn from(error: AuthorityError) -> Self {
        let why = match error {
            AuthorityError::Limited(_) => Refusal::NoMoreCertificates,
            AuthorityError::BadRequest(_) => Refusal::CertificateRequest,
            AuthorityError::Failed(error) => return Self::Failed(error),
        };
        warn!(name: "certificate_function.refused_by_authority", %error, "Let's Encrypt refused");
        Self::Refused(why)
    }
}
