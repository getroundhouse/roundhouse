//! A link to something the hub keeps, `roundhouse://<kind>/<id>`, which a tool takes and returns, and a prompt the hub
//! writes carries. It says what kind of thing it names, so one form serves every kind. The link a device pairs by is
//! another thing, [`crate::pairing::PairingLink`].
//!
//! The ID is percent-encoded but for what a URL never needs escaped, so any ID reads back as itself, and a UUID is
//! written as it is.

use std::fmt;
use std::str::FromStr;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::model::{ProjectId, ProposalId, SessionId, WorkspaceId};

const SCHEME: &str = "roundhouse://";

/// What a URL never needs escaped, as RFC 3986 has it.
const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Link {
    Project(ProjectId),
    Workspace(WorkspaceId),
    /// Written `chat`, the word agents and people read.
    Session(SessionId),
    Proposal(ProposalId),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("this isn't a Roundhouse link, which starts {SCHEME}")]
    NotALink,
    /// One a newer build writes, or a kind misspelt.
    #[error("this build of Roundhouse doesn't know links to a {0}")]
    UnknownKind(String),
    #[error("a link to a {0} is {SCHEME}{0}/ and its ID, as Roundhouse wrote it")]
    Malformed(&'static str),
}

impl Link {
    /// Even unrecognized Roundhouse addresses stay inside the app.
    pub fn uses_scheme(text: &str) -> bool {
        text.get(..SCHEME.len()).is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME))
    }

    /// As the link writes it.
    pub fn kind(&self) -> &'static str {
        match self {
            Link::Project(_) => "project",
            Link::Workspace(_) => "workspace",
            Link::Session(_) => "chat",
            Link::Proposal(_) => "proposal",
        }
    }

    fn id(&self) -> &str {
        match self {
            Link::Project(id) => id.as_str(),
            Link::Workspace(id) => id.as_str(),
            Link::Session(id) => id.as_str(),
            Link::Proposal(id) => id.as_str(),
        }
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let encoded = utf8_percent_encode(self.id(), ESCAPED);
        write!(f, "{SCHEME}{}/{encoded}", self.kind())
    }
}

impl FromStr for Link {
    type Err = LinkError;

    /// The scheme is read without case, as a URL's is, and nothing may follow the ID.
    fn from_str(link: &str) -> Result<Self, Self::Err> {
        if !Self::uses_scheme(link) {
            return Err(LinkError::NotALink);
        }
        let path = &link[SCHEME.len()..];
        let (kind, rest) = path.split_at(path.find(['/', '?', '#']).unwrap_or(path.len()));
        let id = rest.strip_prefix('/');
        match kind {
            "project" => Ok(Link::Project(id_of(id, "project")?.into())),
            "workspace" => Ok(Link::Workspace(id_of(id, "workspace")?.into())),
            "proposal" => Ok(Link::Proposal(id_of(id, "proposal")?.into())),
            "chat" => Ok(Link::Session(id_of(id, "chat")?.into())),
            _ => Err(LinkError::UnknownKind(kind.to_string())),
        }
    }
}

/// Only as this build writes it, which is decoded and written again to see.
fn id_of(written: Option<&str>, kind: &'static str) -> Result<String, LinkError> {
    let written = written.filter(|written| !written.is_empty()).ok_or(LinkError::Malformed(kind))?;
    let id = percent_decode_str(written).decode_utf8().map_err(|_| LinkError::Malformed(kind))?;
    if utf8_percent_encode(&id, ESCAPED).to_string() != written {
        return Err(LinkError::Malformed(kind));
    }
    Ok(id.into_owned())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;

    #[test]
    fn each_link_names_its_kind_and_its_id() {
        let uuid = "0b7f7c3e-5d2a-4f43-9d1e-2a4c7e9b1f00";
        for (link, written) in [
            (Link::Project(uuid.into()), "project"),
            (Link::Workspace(uuid.into()), "workspace"),
            (Link::Session(uuid.into()), "chat"),
            (Link::Proposal(uuid.into()), "proposal"),
        ] {
            assert_eq!(link.to_string(), format!("roundhouse://{written}/{uuid}"));
            assert_eq!(format!("ROUNDHOUSE://{written}/{uuid}").parse(), Ok(link));
        }
        assert_eq!("roundhouse://chat/c".parse(), Ok(Link::Session("c".into())));
    }

    #[test]
    fn what_isnt_a_link_this_build_writes_is_refused_saying_why() {
        let refused = |link: &str| link.parse::<Link>().unwrap_err();

        assert_eq!(refused("https://github.com/o/r/pull/7"), LinkError::NotALink);
        assert_eq!(refused("roundhouse://pair?v=1"), LinkError::UnknownKind("pair".into()));
        assert_eq!(refused("roundhouse://session/s"), LinkError::UnknownKind("session".into()));
        assert_eq!(refused("roundhouse://follow/f"), LinkError::UnknownKind("follow".into()));
        for path in ["question/q", "queued/p"] {
            assert_eq!(refused(&format!("roundhouse://chat/c/{path}")), LinkError::Malformed("chat"));
        }
        for kind in ["project", "workspace", "chat", "proposal"] {
            for malformed in [
                "roundhouse://{kind}",
                "roundhouse://{kind}/",
                "roundhouse://{kind}?f",
                "roundhouse://{kind}/a/b",
                "roundhouse://{kind}/a?b",
                "roundhouse://{kind}/a%2",
                "roundhouse://{kind}/%61",
                "roundhouse://{kind}/%FF",
            ] {
                let malformed = malformed.replace("{kind}", kind);
                assert_eq!(refused(&malformed), LinkError::Malformed(kind), "{malformed}");
            }
        }
    }

    fn any_link() -> impl Strategy<Value = Link> {
        prop_oneof![
            ".+".prop_map(|id| Link::Project(id.into())),
            ".+".prop_map(|id| Link::Workspace(id.into())),
            ".+".prop_map(|id| Link::Session(id.into())),
            ".+".prop_map(|id| Link::Proposal(id.into())),
        ]
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn every_link_reads_back_as_itself(link in any_link()) {
            prop_assert_eq!(link.to_string().parse::<Link>(), Ok(link));
        }

        #[test]
        fn anything_after_the_scheme_is_read_without_panicking(rest in ".{0,200}") {
            let _ = format!("roundhouse://{rest}").parse::<Link>();
        }
    }
}
