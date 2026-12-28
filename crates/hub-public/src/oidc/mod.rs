//! The hub as an `OpenID` Connect (OIDC) issuer, as `docs/decisions/aws-trusts-the-hub.md` says. It signs tokens that
//! say which project a workspace is in, and shows the public files that AWS checks them with.

mod files;
mod issuer;
mod signing_key;
mod token;

pub(crate) use files::{DISCOVERY, Files, KEYS};
pub use issuer::{Issuer, NotIssued};
pub use token::ForAws;
