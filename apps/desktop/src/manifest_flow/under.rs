//! A private app can be installed only where it's made.

use thiserror::Error;

/// The longest name GitHub gives an organization.
const LONGEST: usize = 39;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Under {
    /// Whoever the person is signed in to GitHub as, in the browser.
    Account,
    Organization(Organization),
}

impl Under {
    pub(crate) fn form(&self) -> String {
        match self {
            Under::Account => "https://github.com/settings/apps/new".to_string(),
            Under::Organization(organization) => {
                format!("https://github.com/organizations/{}/settings/apps/new", organization.0)
            }
        }
    }
}

/// An organization's name as GitHub takes one, so it can go in the address of its form as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Organization(String);

#[derive(Debug, Error, PartialEq, Eq)]
#[error("{0:?} isn't the name of an organization on GitHub")]
pub(crate) struct NotAnOrganization(pub(crate) String);

impl Organization {
    /// Spaces around it are left out.
    pub(crate) fn parse(name: &str) -> Result<Organization, NotAnOrganization> {
        let name = name.trim();
        let allowed = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let hyphens_apart = !name.starts_with('-') && !name.ends_with('-') && !name.contains("--");
        if name.is_empty() || name.len() > LONGEST || !allowed || !hyphens_apart {
            return Err(NotAnOrganization(name.to_string()));
        }
        Ok(Organization(name.to_string()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}
