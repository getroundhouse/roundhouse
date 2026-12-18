use protocol::model::{ProjectId, ToolScopes, ToolServerId, ToolServerName, ToolServerPlace, ToolServerUrl};
use tool_sign_in::{Issuer, Registration};

use super::editing::Changes;
use super::kept::KeptSignIn;
use crate::login_files::LoginFile;

#[derive(Debug)]
pub(crate) struct SigningIn {
    pub(super) to: To,
    pub(super) url: ToolServerUrl,
    pub(super) before: Option<Before>,
    pub(crate) reviewed: Option<super::Reviewed>,
}

#[derive(Debug)]
pub(super) struct Before {
    issuer: Issuer,
    asks: ToolScopes,
    wanted: ToolScopes,
    selected: ToolScopes,
    registration: Option<Registration>,
}

impl Before {
    pub(super) fn of(kept: KeptSignIn) -> Self {
        let (issuer, asks) = (kept.renewable.issuer().clone(), kept.to_ask_for());
        let requested = kept.renewable.scopes();
        let selected = if kept.granted.is_empty() {
            requested.clone()
        } else if requested.has("offline_access") {
            // Token responses are stored without the refresh permission. Keep its checkbox as it was.
            kept.granted.and(&ToolScopes::of(["offline_access"]))
        } else {
            kept.granted
        };
        Self { issuer, asks, selected, wanted: kept.wants, registration: kept.registration }
    }

    pub(super) fn moved(self) -> Self {
        Self { asks: ToolScopes::default(), selected: ToolScopes::default(), wanted: ToolScopes::default(), ..self }
    }
}

#[derive(Debug)]
pub(super) enum To {
    New {
        id: ToolServerId,
        name: ToolServerName,
        project: Option<ProjectId>,
    },
    /// Its file, which no other server's ever is.
    Again {
        id: ToolServerId,
        file: LoginFile,
    },
    /// A server to make `changes` to, which was at `at` as the sign-in started, with this file if it named one.
    Edit {
        id: ToolServerId,
        changes: Changes,
        at: ToolServerPlace,
        file: Option<LoginFile>,
    },
}

impl To {
    pub(super) fn there(&self) -> Option<&ToolServerId> {
        match self {
            To::New { .. } => None,
            To::Again { id, .. } | To::Edit { id, .. } => Some(id),
        }
    }

    pub(super) fn file(&self) -> Option<&LoginFile> {
        match self {
            To::New { .. } => None,
            To::Again { file, .. } => Some(file),
            To::Edit { file, .. } => file.as_ref(),
        }
    }
}

impl SigningIn {
    pub(crate) fn url(&self) -> &ToolServerUrl {
        &self.url
    }

    /// The scopes asked of `issuer` before, as [`KeptSignIn::to_ask_for`] says. What's of another authorization server
    /// is nothing to this one.
    pub(crate) fn asked_before(&self, issuer: &Issuer) -> ToolScopes {
        let before = self.before.as_ref().filter(|before| before.issuer == *issuer);
        before.map_or_default(|before| before.asks.clone())
    }

    pub(crate) fn permissions(&self, way: &tool_sign_in::Way) -> (ToolScopes, ToolScopes) {
        let before = self.before.as_ref().filter(|before| before.issuer == *way.issuer());
        let required = before.map_or_else(|| way.required().clone(), |b| way.required().clone().and(&b.wanted));
        let selected = before.map_or_else(|| required.clone(), |b| required.clone().and(&b.selected));
        (required, selected)
    }

    pub(crate) fn registered(&self) -> Option<(&ToolServerId, &Registration)> {
        Some((self.to.there()?, self.before.as_ref()?.registration.as_ref()?))
    }
}
