use protocol::client::{Request, drafts};

use super::{Agreed, DraftChange, Said};
use crate::{Connection, Prepared, Result};

pub(super) enum Save {
    Composer(Edit<drafts::SessionDraft>),
    Decision(Edit<drafts::SessionDecisionDraft>),
    Question(Edit<drafts::ChatQuestionDraft>),
    Comment(Edit<drafts::WorkspaceCommentDraft>),
    NewWorkspace(Edit<drafts::NewWorkspaceDraftKeep>),
}

impl Save {
    pub(super) fn new(change: DraftChange, typed_at_ms: i64) -> Self {
        match change {
            DraftChange::Composer(id, draft) => {
                Self::Composer(Edit::new(drafts::SessionDraft { id, draft, typed_at_ms: Some(typed_at_ms) }))
            }
            DraftChange::Question(q) => Self::Question(Edit::new(drafts::ChatQuestionDraft { change: q, typed_at_ms })),
            DraftChange::Decision(id, draft) => Self::Decision(Edit::new(drafts::SessionDecisionDraft { id, draft })),
            DraftChange::Comment(id, draft) => Self::Comment(Edit::new(drafts::WorkspaceCommentDraft { id, draft })),
            DraftChange::NewWorkspace(draft) => Self::NewWorkspace(Edit::new(drafts::NewWorkspaceDraftKeep { draft })),
        }
    }

    /// None leaves this edit pending until a compatible connection or a newer edit takes its place.
    pub(super) fn send(&mut self, connection: &Connection) -> Option<Result<Saved>> {
        match self {
            Self::Composer(edit) => edit.send(
                connection,
                |sent, session| {
                    sent.draft.text == session.draft.text
                        && sent.draft.files.iter().eq(session.draft.files.iter().map(|file| &file.id))
                },
                |session| Agreed { rev: session.rev, said: Said::Composer(session.draft) },
            ),
            Self::Question(edit) => edit.send(
                connection,
                |sent, q| sent.change.answers == q.draft,
                |q| Agreed { rev: q.rev, said: Said::Question(q.draft) },
            ),
            Self::Decision(edit) => edit.send(
                connection,
                |sent, session| sent.draft == session.decision_draft,
                |session| Agreed { rev: session.rev, said: Said::Decision(session.decision_draft) },
            ),
            Self::Comment(edit) => edit.send(
                connection,
                |sent, workspace| sent.draft == workspace.comment_draft,
                |workspace| Agreed { rev: workspace.rev, said: Said::Comment(workspace.comment_draft) },
            ),
            Self::NewWorkspace(edit) => edit.send(
                connection,
                |sent, kept| {
                    let draft = &sent.draft;
                    draft.text == kept.text
                        && draft.files.iter().eq(kept.files.iter().map(|file| &file.id))
                        && draft.agent == kept.agent
                        && draft.project_id == kept.project_id
                        && draft.repository_id == kept.repository_id
                        && draft.model == kept.model
                        && draft.effort == kept.effort
                        && draft.mode == kept.mode
                },
                |kept| Agreed { rev: kept.rev, said: Said::new_workspace(&kept) },
            ),
        }
    }
}

pub(super) struct Saved {
    pub(super) copy: Agreed,
    /// A replay returns the current record. Another device may have changed it since our write.
    pub(super) changed_since: bool,
}

/// Prepare on the first attempt, since the edit may have been typed offline.
pub(super) struct Edit<R> {
    request: R,
    prepared: Option<Box<Prepared<R>>>,
}

impl<R: Request + Clone> Edit<R> {
    fn new(request: R) -> Self {
        Self { request, prepared: None }
    }

    fn send(
        &mut self,
        connection: &Connection,
        matches: fn(&R, &R::Reply) -> bool,
        copy: fn(R::Reply) -> Agreed,
    ) -> Option<Result<Saved>> {
        let retry = self.prepared.is_some();
        if !retry {
            self.prepared = connection.prepare(self.request.clone()).map(Box::new);
        }
        let answer = match &self.prepared {
            Some(call) => connection.try_call_prepared(call)?,
            // Goes at client protocol 7. Without JSON retry support, the client waits for a new connection.
            None => match connection.call(self.request.clone()) {
                Err(error) if error.no_response() && !error.is_disconnected() => return None,
                answer => answer,
            },
        };
        Some(answer.map(|reply| Saved { changed_since: retry && !matches(&self.request, &reply), copy: copy(reply) }))
    }
}
