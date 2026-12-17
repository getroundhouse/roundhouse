use std::collections::HashMap;

use protocol::client::records;
use protocol::client::repositories::{Member, RepositoriesClient, Selection};
use protocol::model::{ProjectId, RepoOrigin};

use crate::{ClientError, Connection, Result};

// Goes at client protocol 7. The CLI can then use Selection and its required first member directly.
pub struct RepositorySelection {
    pub id: ProjectId,
    pub name: String,
    /// Only a hub from before repository IDs can return no members.
    pub repositories: Vec<Member>,
    pub origin: RepoOrigin,
}

impl Connection {
    pub fn repository_selections(&self) -> Result<Vec<RepositorySelection>> {
        if self.application_client().is_none() {
            return Ok(legacy(self.call(records::ProjectList)?));
        }
        let list = self.snapshot(|client| RepositoriesClient::new(client).selections().snapshot())?;
        // A disconnect can signal revocation while the completed list waits for the caller.
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        Ok(list.projects.into_iter().map(RepositorySelection::from).collect())
    }
}

impl From<Selection> for RepositorySelection {
    fn from(Selection { id, name, first, rest }: Selection) -> Self {
        let origin = first.origin.clone();
        let repositories = std::iter::once(first).chain(rest).collect();
        Self { id, name, repositories, origin }
    }
}

// Goes at client protocol 7. Six sends the primary origin even when it omits repository IDs.
fn legacy(list: records::Projects) -> Vec<RepositorySelection> {
    let mut members = HashMap::<_, Vec<_>>::new();
    for r in list.repositories {
        members.entry(r.project_id).or_default().push(Member { id: r.id, name: r.name, origin: r.origin });
    }
    list.projects
        .into_iter()
        .map(|p| RepositorySelection {
            repositories: members.remove(&p.id).unwrap_or_default(),
            id: p.id,
            name: p.name,
            origin: p.origin,
        })
        .collect()
}
