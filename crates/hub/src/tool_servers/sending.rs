//! Worked out in one place, under the servers' lock, and kept as it changes for each worker's link to follow.

use std::collections::HashMap;
use std::fmt;

use protocol::model::{ProjectId, ToolServer, ToolServerAuth, ToolServerId, ToolSignInId};
use protocol::worker::{ProxiedServer, ServerHeader, ServerHeaderValue, ServerSignIn, TokenNumber, ToolServersSet};
use tokio::sync::watch;
use tracing::{error, warn};

use super::as_sent::Change;
use super::secret::{ToolServerSecret, as_sent};
use super::{ServersAsSent, ToolServers};
use crate::login_files::{Locked, LoginFile, Stored};
use crate::store::{InProjects, StoreError};

/// Every project's, so each worker's link takes its project's from it. It isn't `Debug`, since nothing but a worker is
/// told of the keys.
#[derive(Clone, Default)]
pub(crate) struct SentToolServers {
    sent: Vec<Sent>,
    as_sent: ServersAsSent,
    last: Change,
    left_out: Vec<(ToolServerId, LeftOut)>,
}

#[derive(Clone, PartialEq, Eq)]
struct Sent {
    server: ProxiedServer,
    projects: InProjects,
}

impl SentToolServers {
    /// What the worker of a workspace of `project` is sent, which is the servers that project has, and how it then
    /// has each. So a server's key reaches no machine but those of its projects' workspaces.
    pub(crate) fn to(&self, project: &ProjectId) -> (ToolServersSet, ServersAsSent) {
        let theirs = self.sent.iter().filter(|sent| sent.projects.has(project));
        let servers: Vec<ProxiedServer> = theirs.map(|sent| sent.server.clone()).collect();
        let as_sent = self.as_sent.of_only(servers.iter().map(|server| &server.id));
        (ToolServersSet { servers }, as_sent)
    }

    /// Every project's servers, as a worker would be sent them.
    #[cfg(test)]
    pub(crate) fn set(&self) -> ToolServersSet {
        ToolServersSet { servers: self.sent.iter().map(|sent| sent.server.clone()).collect() }
    }

    #[cfg(test)]
    pub(crate) fn as_sent(&self) -> &ServersAsSent {
        &self.as_sent
    }

    /// Whatever is left out and why.
    fn sends_as(&self, other: &SentToolServers) -> bool {
        self.sent == other.sent && self.as_sent == other.as_sent
    }

    fn add(
        &mut self,
        before: &SentToolServers,
        sent: Sent,
        signed_in_by: Option<ToolSignInId>,
        saved_anyway: Option<&ToolServerId>,
    ) {
        let was = before.sent.iter().find(|was| was.server.id == sent.server.id).map(|was| &was.server);
        let saved_anyway = saved_anyway == Some(&sent.server.id);
        let as_sent = before.as_sent.after(was, &sent.server, signed_in_by, saved_anyway, &mut self.last);
        self.as_sent.set(sent.server.id.clone(), as_sent);
        self.sent.push(sent);
    }
}

/// What a call left out, which the log says, so never with what was read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LeftOut {
    UnknownAuth,
    UnknownProjects,
    Newer,
    Gone,
    Unreadable(std::io::ErrorKind),
}

impl fmt::Display for LeftOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LeftOut::UnknownAuth => f.write_str("only a newer build knows how it knows the person"),
            LeftOut::UnknownProjects => f.write_str("only a newer build knows which projects have it"),
            LeftOut::Newer => f.write_str("only a newer build can read its key or its sign-in"),
            LeftOut::Gone => f.write_str("its key or its sign-in is gone"),
            LeftOut::Unreadable(kind) => write!(f, "its file can't be read: {kind}"),
        }
    }
}

impl ToolServers {
    /// They change under the servers' lock, in the order the changes were made. Each worker's link follows them on its
    /// own task, so nothing is sent to a worker under the lock, and no change waits on a worker.
    pub(crate) fn sent(&self) -> watch::Receiver<SentToolServers> {
        self.sent.subscribe()
    }

    /// `None` when `project`'s workers aren't sent it, or the hub hasn't it.
    pub(crate) fn sent_server(&self, id: &ToolServerId, project: &ProjectId) -> Option<ProxiedServer> {
        let sent = self.sent.borrow();
        let theirs = sent.sent.iter().find(|sent| sent.server.id == *id && sent.projects.has(project));
        theirs.map(|sent| sent.server.clone())
    }

    /// Works out what workers are sent whether `change` worked or not, since one that failed part way can have changed
    /// something.
    pub(super) fn changing<T, E>(
        &self,
        change: impl FnOnce(&Locked<'_, ToolServerSecret>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.changing_saved(None, change)
    }

    pub(super) fn changing_saved<T, E>(
        &self,
        saved_anyway: Option<&ToolServerId>,
        change: impl FnOnce(&Locked<'_, ToolServerSecret>) -> Result<T, E>,
    ) -> Result<T, E> {
        let files = self.files.lock();
        let changed = change(&files);
        self.publish(&files, saved_anyway);
        changed
    }

    /// If they can't be read, workers have what they were last sent until the next change.
    pub(super) fn publish(&self, files: &Locked<'_, ToolServerSecret>, saved_anyway: Option<&ToolServerId>) {
        let worked_out = self.worked_out(files, &self.sent.borrow(), saved_anyway);
        let worked_out = match worked_out {
            Ok(worked_out) => worked_out,
            Err(error) => {
                error!(
                    name: "tool_servers.read_failed",
                    %error,
                    "Couldn't read the tool servers, so workers have those they were last sent"
                );
                return;
            }
        };
        // A change only in which are left out, or why, sends workers nothing, and is only logged.
        self.sent.send_if_modified(|current| {
            let modified = !current.sends_as(&worked_out);
            if modified || current.left_out != worked_out.left_out {
                for (id, why) in &worked_out.left_out {
                    warn!(name: "tool_servers.left_out", %id, %why, "Workers aren't sent a tool server");
                }
            }
            *current = worked_out;
            modified
        });
    }

    fn worked_out(
        &self,
        files: &Locked<'_, ToolServerSecret>,
        before: &SentToolServers,
        saved_anyway: Option<&ToolServerId>,
    ) -> Result<SentToolServers, StoreError> {
        let named = self.store.tool_servers_with_secrets()?.into_iter().map(|(server, file)| (server.id, file));
        let secrets: HashMap<_, _> = named.collect();
        let mut worked_out = SentToolServers { last: before.last, ..SentToolServers::default() };
        for (server, projects) in self.store.tool_servers_in_projects()? {
            if projects == InProjects::Unknown {
                worked_out.left_out.push((server.id, LeftOut::UnknownProjects));
                continue;
            }
            let file = secrets.get(&server.id).and_then(Option::as_ref);
            match knows_by(&server.auth, || secret(files, file)) {
                Ok(known) => {
                    let signed_in_by = if let Known::SignedIn { by, .. } = &known { Some(by.clone()) } else { None };
                    worked_out.add(before, sent(server, projects, known), signed_in_by, saved_anyway);
                }
                Err(why) => worked_out.left_out.push((server.id, why)),
            }
        }
        Ok(worked_out)
    }
}

pub(super) enum Known {
    Not,
    By(ServerHeader),
    /// Its access token, the token `number` of those it has had.
    SignedIn {
        header: ServerHeader,
        number: TokenNumber,
        by: ToolSignInId,
    },
    NeedsSignIn,
}

pub(super) fn knows_by(
    auth: &ToolServerAuth,
    secret: impl FnOnce() -> Result<ToolServerSecret, LeftOut>,
) -> Result<Known, LeftOut> {
    match auth {
        ToolServerAuth::Key { header } => {
            let ToolServerSecret::Key(key) = secret()? else { return Err(LeftOut::Gone) };
            let value = ServerHeaderValue::new(as_sent(header, &key));
            Ok(Known::By(ServerHeader { name: header.clone(), value }))
        }
        // Its file says how it stands, and its record says what the file does.
        ToolServerAuth::SignIn { status: _ } => {
            let ToolServerSecret::SignIn(kept) = secret()? else { return Err(LeftOut::Gone) };
            Ok(match kept.tokens {
                Some(tokens) => Known::SignedIn {
                    header: ServerHeader::bearer(tokens.access.as_str()),
                    number: kept.number,
                    by: kept.made_by,
                },
                None => Known::NeedsSignIn,
            })
        }
        ToolServerAuth::Neither => Ok(Known::Not),
        ToolServerAuth::Unknown => Err(LeftOut::UnknownAuth),
    }
}

pub(super) fn secret(
    files: &Locked<'_, ToolServerSecret>,
    file: Option<&LoginFile>,
) -> Result<ToolServerSecret, LeftOut> {
    match files.read(file.ok_or(LeftOut::Gone)?) {
        Ok(Stored::Secret(secret)) => Ok(secret),
        Ok(Stored::Newer) => Err(LeftOut::Newer),
        Ok(Stored::Nothing) => Err(LeftOut::Gone),
        Err(e) => Err(LeftOut::Unreadable(e.kind())),
    }
}

fn sent(server: ToolServer, projects: InProjects, known: Known) -> Sent {
    let (header, sign_in) = match known {
        Known::Not => (None, None),
        Known::By(header) => (Some(header), None),
        Known::SignedIn { header, number, by: _ } => (Some(header), Some(ServerSignIn::Works { token: number })),
        Known::NeedsSignIn => (None, Some(ServerSignIn::NeedsSignIn)),
    };
    let ToolServer { id, name, url, auth: _, rev: _ } = server;
    Sent { server: ProxiedServer { id, name: name.for_agents(), label: name, url, header, sign_in }, projects }
}
