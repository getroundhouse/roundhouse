use protocol::model::{ToolServer, ToolServerAuth, ToolServerAuthEdit, ToolServerUrl, ToolSignInStatus};

use super::typed::key_typed;
use super::{Typed, TypedAuth, Way};

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub(super) url: Url,
    pub(super) takes: Takes,
    sent: Sent,
}

/// What a client sends of an edit: only what's changed, so what another client has changed meanwhile stays. Each is as
/// it was typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub name: Option<String>,
    pub url: Option<String>,
    /// `None` where that hasn't changed, and for a sign-in, which is the person's to approve first.
    pub auth: Option<ToolServerAuthEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Url {
    /// The same server's, as it was or by another query, or what isn't a URL yet. The hub refuses that, so it's taken
    /// as unchanged, and what's said doesn't change with each key. It's still sent, for the hub to say why.
    SameServer,
    Moved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Takes {
    StayingSignedIn,
    SignIn,
    KeyOrTheKept,
    WhatsTyped,
}

impl Edit {
    pub(super) fn of(was: &ToolServer, typed: &Typed) -> Edit {
        let url = Url::of(&typed.url, &was.url);
        let changed = |typed: &str, was: &str| (typed.trim() != was).then(|| typed.to_owned());
        let sent = Sent {
            name: changed(&typed.name, was.name.as_str()),
            url: changed(&typed.url, was.url.as_str()),
            auth: auth(was, typed),
        };
        Edit { url, takes: takes(was, typed.auth.way(), url), sent }
    }

    pub fn signs_in(&self) -> bool {
        self.takes == Takes::SignIn
    }

    /// Whether the server's key is kept where none is typed.
    pub fn keeps_a_key(&self) -> bool {
        self.takes == Takes::KeyOrTheKept
    }

    pub fn into_sent(self) -> Sent {
        self.sent
    }
}

impl Url {
    fn of(typed: &str, was: &ToolServerUrl) -> Url {
        match ToolServerUrl::typed(typed) {
            Ok(url) if !url.is_same_server(was) => Url::Moved,
            Ok(_) | Err(_) => Url::SameServer,
        }
    }
}

fn takes(was: &ToolServer, way: Way, url: Url) -> Takes {
    let same = Way::of(&was.auth) == Some(way) && url != Url::Moved;
    match way {
        Way::SignIn if !same => Takes::SignIn,
        Way::SignIn if is_signed_in(&was.auth) => Takes::StayingSignedIn,
        Way::Key if same => Takes::KeyOrTheKept,
        Way::SignIn | Way::Key | Way::Neither => Takes::WhatsTyped,
    }
}

fn is_signed_in(auth: &ToolServerAuth) -> bool {
    matches!(
        auth,
        ToolServerAuth::SignIn {
            status: ToolSignInStatus::Works | ToolSignInStatus::CantRenew | ToolSignInStatus::NeedsMoreAccess
        }
    )
}

fn auth(was: &ToolServer, typed: &Typed) -> Option<ToolServerAuthEdit> {
    match &typed.auth {
        TypedAuth::SignIn => None,
        TypedAuth::Neither if was.auth == ToolServerAuth::Neither => None,
        TypedAuth::Neither => Some(ToolServerAuthEdit::Neither),
        TypedAuth::Key { header, key } => {
            let key = key_typed(key).cloned();
            let as_it_was = matches!(&was.auth, ToolServerAuth::Key { header: was } if was.as_str() == header);
            if as_it_was && key.is_none() {
                return None;
            }
            Some(ToolServerAuthEdit::Key { header: header.clone(), key, url: typed.url.clone() })
        }
    }
}
