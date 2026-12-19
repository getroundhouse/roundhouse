use protocol::client::projects::{Change, ProjectList, Projects, Rename, RenameOutcome};
use rrpc::{Context, Error, Feed, HandlerResult, Result};

use crate::hub::projects::changes;
use crate::hub::{Counted, Hub, off_thread};
use crate::server::lists::{List, failure};
use crate::server::rpc::Service;
use crate::store::{Renaming, Scan};

impl Projects for Service {
    async fn rename(&self, cx: Context, request: Rename) -> HandlerResult<RenameOutcome> {
        let count = Counted::request(&self.hub);
        self.access.authorize().map_err(|e| failure(e.code))?;
        let accepted =
            RenameOutcome::Renamed(rrpc::AtRevision { value: request.name.trim().to_owned(), revision: u64::MAX });
        self.limits.check_reply(cx.method(), &accepted)?;
        let (hub, access, deadline) = (self.hub.clone(), self.access.clone(), cx.deadline());
        let result = off_thread(move || {
            // Shutdown must still see an admitted write while its caller is gone.
            let _count = count;
            hub.rename_on_writer(&access, &request, Some(deadline))
        })
        .await
        .map_err(|e| failure(e.code))?;
        match result {
            Renaming::TimedOut => Err(Error::Timeout),
            Renaming::Applied(project) => {
                cx.reply(RenameOutcome::Renamed(rrpc::AtRevision { value: project.name, revision: project.rev.get() }))
            }
            Renaming::EmptyName => cx.reply(RenameOutcome::EmptyName),
            Renaming::ControlCharacter => cx.reply(RenameOutcome::ControlCharacter),
            Renaming::ProjectMissing => cx.reply(RenameOutcome::ProjectMissing),
        }
    }

    async fn summaries(&self, cx: Context) -> Result<Feed<ProjectList, Change>> {
        self.list(cx, self.hub.project_changes()).await
    }
}

impl List for ProjectList {
    type Change = Change;

    async fn read(hub: &Hub, scan: Scan) -> Result<(Self, Option<i64>)> {
        let list = hub.blocking(move |store| store.project_summaries(&scan)).await.map_err(|e| failure(e.code))?;
        Ok((list, None))
    }

    fn through(&self) -> u64 {
        self.through.get()
    }

    fn changes(&self, next: &Self) -> Option<Change> {
        changes(self, next)
    }
}
