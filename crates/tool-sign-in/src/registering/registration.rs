use serde::{Deserialize, Serialize};

use crate::{ClientId, Issuer, RedirectUri};

/// It has no secret in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    pub(crate) client_id: ClientId,
    pub(crate) issuer: Issuer,
    pub(crate) redirect_uris: Vec<RedirectUri>,
}

impl Registration {
    pub(super) fn is_for(&self, issuer: &Issuer, redirect: &RedirectUri) -> bool {
        self.issuer == *issuer && self.redirect_uris.contains(redirect)
    }
}
