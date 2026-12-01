use protocol::client::tool_servers::ToolServerAdd;
use protocol::model::{ToolServer, ToolServerAuth, ToolServerAuthGiven, ToolServerId, ToolServerKey};

use super::{Edit, Sent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    SignIn,
    Key,
    Neither,
}

impl Way {
    /// In the order a client offers them.
    pub const ALL: [Way; 3] = [Way::SignIn, Way::Key, Way::Neither];

    /// `None` for one only a newer hub has.
    pub(super) fn of(auth: &ToolServerAuth) -> Option<Way> {
        match auth {
            ToolServerAuth::SignIn { .. } => Some(Way::SignIn),
            ToolServerAuth::Key { .. } => Some(Way::Key),
            ToolServerAuth::Neither => Some(Way::Neither),
            ToolServerAuth::Unknown => None,
        }
    }
}

/// What's typed is as it was typed, spaces and all, since the hub checks it.
#[derive(Clone, Debug)]
pub struct Typed {
    pub name: String,
    pub url: String,
    pub auth: TypedAuth,
}

#[derive(Clone, Debug)]
pub enum TypedAuth {
    SignIn,
    /// By a key, sent in `header`. A key of nothing but spaces is none.
    Key {
        header: String,
        key: ToolServerKey,
    },
    Neither,
}

impl TypedAuth {
    pub fn way(&self) -> Way {
        match self {
            TypedAuth::SignIn => Way::SignIn,
            TypedAuth::Key { .. } => Way::Key,
            TypedAuth::Neither => Way::Neither,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Add,
    Save,
    /// Signs in, and adds or saves the server once that's approved.
    SignIn,
}

impl Typed {
    pub fn edit_of(&self, was: &ToolServer) -> Edit {
        Edit::of(was, self)
    }

    pub fn does(&self, was: Option<&ToolServer>) -> Does {
        match was.map(|was| self.edit_of(was)) {
            None if self.auth.way() == Way::SignIn => Does::SignIn,
            None => Does::Add,
            Some(edit) if edit.signs_in() => Does::SignIn,
            Some(_) => Does::Save,
        }
    }

    pub fn is_complete(&self, was: Option<&ToolServer>) -> bool {
        let auth = match &self.auth {
            TypedAuth::Key { header, key } => {
                filled(header) && (key_typed(key).is_some() || was.is_some_and(|was| self.edit_of(was).keeps_a_key()))
            }
            TypedAuth::SignIn | TypedAuth::Neither => true,
        };
        filled(&self.url) && filled(&self.name) && auth
    }

    /// Whether saving it asks the server for its tools: not for a server signed in to, whose sign-in says whether it
    /// works, nor an edit that changes nothing of where it is or what it's sent. The hub decides as it saves, so this
    /// is only for what a client says while it waits.
    pub fn is_asked(&self, was: Option<&ToolServer>) -> bool {
        match (self.auth.way(), was) {
            (Way::SignIn, _) => false,
            (Way::Key | Way::Neither, None) => true,
            (Way::Key | Way::Neither, Some(was)) => {
                let Sent { url, auth, .. } = self.edit_of(was).into_sent();
                url.is_some() || auth.is_some()
            }
        }
    }

    /// `None` for one to sign in to, which is the person's to approve first.
    pub fn added(&self, id: &ToolServerId) -> Option<ToolServerAdd> {
        let auth = match &self.auth {
            TypedAuth::SignIn => return None,
            TypedAuth::Key { header, key } => ToolServerAuthGiven::Key { header: header.clone(), key: key.clone() },
            TypedAuth::Neither => ToolServerAuthGiven::Neither,
        };
        Some(ToolServerAdd { id: id.clone(), name: self.name.clone(), url: self.url.clone(), auth })
    }
}

fn filled(typed: &str) -> bool {
    !typed.trim().is_empty()
}

pub(super) fn key_typed(key: &ToolServerKey) -> Option<&ToolServerKey> {
    filled(key.as_str()).then_some(key)
}
