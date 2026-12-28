use std::fmt;

use serde::{Deserialize, Serialize};

/// How many scopes a set has at most, and how long each can be: enough for Slack and Atlassian, but few enough
/// that one that names new ones at each call, or names many, can't have its file and its sign-in's page grow with each.
/// *Unconfirmed.*
const MOST: usize = 128;
const LONGEST: usize = 200;

/// In the order said, each once. As what a sign-in is asked to allow, empty leaves it to the authorization server. On
/// the wire and in a file it's text with a space between each, as OAuth's `scope` parameter has them.
///
/// What isn't a scope, one longer than is kept, and any past as many as are kept are left out as they're read, so every
/// set is bounded. [`ToolScopes::said`] reads what another machine said only where none of it is left out.
#[rrpc::message(transparent)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct ToolScopes(#[cbor(decode_with = "bounded")] Vec<String>);

fn bounded<C>(
    decoder: &mut rrpc::minicbor::Decoder<'_>,
    _: &mut C,
) -> Result<Vec<String>, rrpc::minicbor::decode::Error> {
    let mut scopes = ToolScopes::default();
    for scope in decoder.array_iter::<&str>()? {
        scopes.add(scope?);
    }
    Ok(scopes.0)
}

impl ToolScopes {
    pub fn of<S: AsRef<str>>(said: impl IntoIterator<Item = S>) -> Self {
        let mut scopes = ToolScopes::default();
        for scope in said {
            scopes.add(scope.as_ref());
        }
        scopes
    }

    /// `None` where `said` names none, where any of it isn't a scope, and where there's more of it than is kept.
    pub fn said(said: &str) -> Option<Self> {
        let mut scopes = ToolScopes::default();
        for scope in said.split(' ').filter(|scope| !scope.is_empty()) {
            // As each is added, so a long text isn't gone through first.
            if !scopes.add(scope) {
                return None;
            }
        }
        (!scopes.is_empty()).then_some(scopes)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    /// Signing in again asks for what was asked for and granted before as well, so nothing that worked stops working.
    #[must_use]
    pub fn and(mut self, others: &ToolScopes) -> Self {
        for scope in &others.0 {
            self.add(scope);
        }
        self
    }

    #[must_use]
    pub fn without(mut self, others: &ToolScopes) -> Self {
        self.0.retain(|scope| !others.has(scope));
        self
    }

    pub fn has_all(&self, others: &ToolScopes) -> bool {
        others.iter().all(|scope| self.has(scope))
    }

    pub fn has(&self, scope: &str) -> bool {
        self.0.iter().any(|had| had == scope)
    }

    /// Whether `scope` is among these after. Leaves out what isn't a scope by RFC 6749, section 3.3, one longer than is
    /// kept, and a new one once there are as many as are kept.
    fn add(&mut self, scope: &str) -> bool {
        let said = !scope.is_empty() && scope.bytes().all(|b| matches!(b, 0x21 | 0x23..=0x5b | 0x5d..=0x7e));
        if self.has(scope) {
            return true;
        }
        let kept = said && scope.len() <= LONGEST && self.0.len() < MOST;
        if kept {
            self.0.push(scope.to_string());
        }
        kept
    }
}

impl From<String> for ToolScopes {
    fn from(said: String) -> Self {
        ToolScopes::of(said.split(' '))
    }
}

impl From<ToolScopes> for String {
    fn from(scopes: ToolScopes) -> Self {
        scopes.to_string()
    }
}

impl fmt::Display for ToolScopes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(" "))
    }
}
