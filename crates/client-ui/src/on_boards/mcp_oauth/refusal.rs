#[derive(Clone, Copy)]
pub enum Refusal {
    Scopes,
    Provider,
    Denied,
}

impl Refusal {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Scopes => "invalid_scope",
            Self::Provider => "admin_policy_enforced",
            Self::Denied => "access_denied",
        }
    }
}
