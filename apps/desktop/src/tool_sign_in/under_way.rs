//! Each stage holds what only it needs, so a sign-in that ends, however it ends, lets go of its port, its page's
//! address and what the person was sent back with.

use client_core::mcp_oauth::Draft;
use client_core::records::Snapshot;
use client_core::tool_server_edits::{Sent, Typed, TypedAuth};
use client_core::tool_servers::{SignIn, SignInStands};
use client_core::tool_sign_ins::NoPage;
use gpui_kit::{SharedString, Task};
use protocol::client::tool_sign_ins::{SIGN_IN_WAITS, ToolSignInReturned, ToolSignInTo};
use protocol::model::{ProjectId, ToolServer, ToolServerId, ToolServerName, ToolServerUrl, ToolSignInId};

use super::page::SignInPage;
use crate::loopback::Bound;

pub(crate) struct UnderWay {
    pub(super) id: ToolSignInId,
    pub(super) to: SignInTo,
    pub(super) stands: Stands,
    pub(super) oauth: Option<Draft>,
}

impl UnderWay {
    pub(crate) fn id(&self) -> &ToolSignInId {
        &self.id
    }

    pub(crate) fn to(&self) -> &SignInTo {
        &self.to
    }

    pub(crate) fn stands(&self) -> &Stands {
        &self.stands
    }

    /// Signing in again from a server's menu has no setup dialog to return to.
    pub(crate) fn setup(&self) -> Option<&Draft> {
        self.oauth.as_ref().filter(|_| !matches!(self.to, SignInTo::Again { .. }))
    }

    fn saved_id(&self) -> Option<&ToolServerId> {
        (!matches!(self.to, SignInTo::New(_))).then(|| self.to.server_id())
    }

    pub(super) fn belongs_to(&self, project: &ProjectId, records: &Snapshot) -> bool {
        records.project(project).is_some_and(|p| {
            self.saved_id().is_none_or(|id| p.has_tool_server(id) && records.tool_server(id).is_some())
        })
    }

    pub(crate) fn why_wait(&self) -> SharedString {
        if self.stands.may_wait() {
            "Finish or cancel the current sign-in first.".into()
        } else {
            "Return to MCP servers to review the failed sign-in.".into()
        }
    }

    /// `None` for one to a new server, which nothing is said of.
    pub(crate) fn of_a_server(&self) -> Option<SignIn> {
        let id = self.saved_id()?;
        let stands = match &self.stands {
            Stands::Starting(_) | Stands::Finishing(_) => {
                SignInStands::UnderWay { id: self.id.clone(), can_reopen: false }
            }
            Stands::Waiting(_) => SignInStands::UnderWay { id: self.id.clone(), can_reopen: true },
            Stands::NoWay(no_page) => SignInStands::CameToNothing(no_page.why().to_string()),
            Stands::TimedOut => SignInStands::CameToNothing(super::words::timed_out(SIGN_IN_WAITS)),
            Stands::Review(why) | Stands::Permissions(why) | Stands::Failed(why) => {
                SignInStands::CameToNothing(why.clone())
            }
        };
        Some(SignIn { to: id.clone(), stands })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SignInTo {
    /// The hub adds it once it's approved.
    New(NewServer),
    /// Signed in to again.
    Again { id: ToolServerId, name: ToolServerName, url: ToolServerUrl },
    /// The hub saves it once it's approved.
    Edited(EditedServer),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewServer {
    pub(crate) project: ProjectId,
    pub(crate) id: ToolServerId,
    pub(crate) name: String,
    pub(crate) url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EditedServer {
    pub(crate) was: ToolServer,
    pub(crate) name: String,
    pub(crate) url: String,
}

impl SignInTo {
    pub(crate) fn again(server: &ToolServer) -> SignInTo {
        SignInTo::Again { id: server.id.clone(), name: server.name.clone(), url: server.url.clone() }
    }

    pub(crate) fn name(&self) -> SharedString {
        match self {
            SignInTo::New(new) => new.name.trim().to_string().into(),
            SignInTo::Again { name, .. } => name.to_string().into(),
            SignInTo::Edited(edited) => edited.name.trim().to_string().into(),
        }
    }

    pub(crate) fn server_id(&self) -> &ToolServerId {
        match self {
            Self::New(new) => &new.id,
            Self::Again { id, .. } => id,
            Self::Edited(edited) => &edited.was.id,
        }
    }

    pub(crate) fn url(&self) -> Option<ToolServerUrl> {
        match self {
            Self::New(new) => ToolServerUrl::typed(&new.url).ok(),
            Self::Again { url, .. } => Some(url.clone()),
            Self::Edited(edited) => ToolServerUrl::typed(&edited.url).ok(),
        }
    }

    pub(super) fn asked(&self) -> ToolSignInTo {
        match self {
            SignInTo::New(NewServer { project, id, name, url }) => ToolSignInTo::NewInProject {
                project: project.clone(),
                id: id.clone(),
                name: name.clone(),
                url: url.clone(),
            },
            SignInTo::Again { id, .. } => ToolSignInTo::Again { id: id.clone() },
            SignInTo::Edited(EditedServer { was, name, url }) => {
                // Only what's changed, as saving the edit without a sign-in sends it.
                let typed = Typed { name: name.clone(), url: url.clone(), auth: TypedAuth::SignIn };
                let Sent { name, url, auth: _ } = typed.edit_of(was).into_sent();
                ToolSignInTo::Edit { id: was.id.clone(), name, url }
            }
        }
    }
}

pub(crate) enum Stands {
    /// It can take as long as 30 seconds.
    Starting(Starting),
    Waiting(Waiting),
    Finishing(Finishing),
    NoWay(NoPage),
    Failed(String),
    TimedOut,
    Review(String),
    Permissions(String),
}

impl Stands {
    pub(crate) fn may_wait(&self) -> bool {
        match self {
            Stands::Starting(_) | Stands::Waiting(_) | Stands::Finishing(_) => true,
            Stands::NoWay(_) | Stands::Failed(_) | Stands::TimedOut | Stands::Review(_) | Stands::Permissions(_) => {
                false
            }
        }
    }
}

/// The listener, which the hub has been told of, and which serves once there's a page.
pub(crate) struct Starting {
    pub(super) bound: Option<Bound>,
}

pub(crate) struct Waiting {
    pub(super) page: SignInPage,
    pub(super) _listening: crate::loopback::Listening<ToolSignInReturned>,
    pub(super) _sent_back: Task<()>,
}

impl Waiting {
    pub(crate) fn host(&self) -> &str {
        self.page.host()
    }
}

/// What the person was sent back with, kept until the hub has answered it.
pub(crate) struct Finishing {
    pub(super) returned: ToolSignInReturned,
    pub(super) sent: Option<(client_core::Round, Task<()>)>,
}
