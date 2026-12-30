use std::collections::HashMap;

use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::related_records::Target;
use protocol::model::{Branches, ChatId, ToolUseId};

use super::Snapshot;
use super::observed::said;
use crate::follows::Subject;

impl Snapshot {
    /// Only the calling chat can match a tool call to the workspace or chat it started.
    pub fn starts(&self, caller: &ChatId) -> HashMap<ToolUseId, Subject> {
        self.starts
            .get(caller)
            .into_iter()
            .flatten()
            .map(|start| {
                let subject = match &start.target {
                    Target::Workspace(id) => Subject::Workspace(id.clone()),
                    Target::Chat(id) => Subject::Chat(id.clone()),
                };
                (start.call.clone(), subject)
            })
            .collect()
    }

    /// `None` until its worker has said, and while nothing follows the workspace.
    pub fn workspace_branches<'a>(&'a self, workspace: &WorkspaceRow) -> Option<&'a Branches> {
        said(&self.workspace_detail(&workspace.id)?.branches)
    }

    pub fn worker_build<'a>(&'a self, workspace: &WorkspaceRow) -> WorkerBuild<'a> {
        let Some(build) = self.workspace_detail(&workspace.id).map(|detail| &detail.build) else {
            return WorkerBuild::NotKnown;
        };
        said(build).and_then(|other| other.said.as_deref()).map_or(WorkerBuild::NotKnown, WorkerBuild::Other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerBuild<'a> {
    /// Not known, as while no worker is connected, or one of the hub's build is, which the hub doesn't say.
    NotKnown,
    /// The build its worker named, which the hub moves the workspace off once nothing in it is at work.
    Other(&'a str),
}

#[cfg(test)]
#[test]
fn starts_belong_to_the_callers_watch_and_a_workspace_wins_over_its_first_chat() {
    use protocol::client::related_records;
    use protocol::client::related_records::{Start, Target};
    use protocol::model::Rev;

    use crate::follows::Subject;
    use crate::records::HubRecords;

    let mut held = HubRecords::default();
    let caller = protocol::model::ChatId::from("caller");
    let list = |starts, rev| related_records::Snapshot {
        chat_id: caller.clone(),
        starts,
        subagents: Vec::new(),
        proposals: Vec::new(),
        open_questions: Vec::new(),
        replies_heard: Vec::new(),
        observations: Vec::new(),
        rev: Rev::new(rev),
    };
    let starts = vec![
        Start { call: "start".into(), target: Target::Workspace("workspace".into()) },
        Start { call: "another".into(), target: Target::Chat("second".into()) },
    ];
    held.want_chat(&caller);
    held.want_chat(&caller);
    assert!(held.related(&std::sync::Arc::new(list(starts.clone(), 2))));
    held.forget_chat(&caller);
    let old = held.snapshot();
    assert_eq!(old.starts(&caller)[&"start".into()], Subject::Workspace("workspace".into()));
    assert_eq!(old.starts(&caller)[&"another".into()], Subject::Chat("second".into()));
    assert!(old.starts(&"elsewhere".into()).is_empty());
    assert!(held.related(&std::sync::Arc::new(list(Vec::new(), 3))));
    assert_eq!(held.snapshot().starts(&caller).len(), 0);
    assert!(held.related(&std::sync::Arc::new(list(starts, 4))));
    assert!(held.forget_chat(&caller));
    assert_eq!(held.snapshot().starts(&caller).len(), 0);
    assert_eq!(old.starts(&caller).len(), 2);
}
