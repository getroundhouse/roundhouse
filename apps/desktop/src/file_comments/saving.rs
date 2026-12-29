//! Feedback belongs to the current workspace draft. Its save never brings back an earlier draft.

use client_core::ClientError;
use client_ui::diff::feed::key_of;
use client_ui::diff::layout::Band;
use gpui_kit::{App, Context, IntoElement, RenderOnce, SharedString, Window};
use protocol::model::{CommentId, DiffSide, Rev};

use super::{Comments, Draft, LineAt};
use crate::review::Review;

pub(super) enum Save {
    Pending,
    Refused(String),
    TimedOut,
    Unknown,
    Deleted,
}

impl Save {
    pub(super) fn failure(error: &ClientError) -> Self {
        match error {
            ClientError::Rpc(rrpc::Error::Timeout) => Self::TimedOut,
            ClientError::Api(_) => Self::Refused(client_core::refusals::reason(error)),
            _ => Self::Unknown,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::TimedOut => "Comment save timed out",
            Self::Refused(_) => "Couldn’t save this comment",
            Self::Deleted => "The original was deleted",
            Self::Unknown => "Comment save unconfirmed",
            Self::Pending => "Saving…",
        }
    }
}

impl Draft {
    pub fn pending(&self) -> bool {
        matches!(self.save, Some(Save::Pending))
    }

    pub(super) fn changed(&self, review: &Review) -> bool {
        self.original
            .is_some_and(|rev| self.editing.as_ref().and_then(|id| review.comment(id)).is_some_and(|c| c.rev != rev))
    }

    pub(super) fn note(&self, review: &Review) -> Option<look::FieldNote> {
        use look::FieldNote::{Error, Warning};
        if self.pending() {
            return None;
        }
        if self.changed(review) {
            return Some(Warning("The saved comment changed. Copy your edit before cancelling this draft.".into()));
        }
        let editing = self.editing.is_some();
        let missing = self.editing.as_ref().is_some_and(|id| review.comment(id).is_none());
        Some(match self.save.as_ref()? {
            Save::Pending => return None,
            Save::Deleted => Warning("The original was deleted. You can add a new comment.".into()),
            Save::Refused(reason) => Error(format!("Couldn’t save this comment. {reason}").into()),
            Save::TimedOut if missing => Warning("Save timed out. Check the saved comment before trying again.".into()),
            Save::TimedOut => client_ui::line_comment::timeout(editing),
            Save::Unknown => Warning("Couldn’t confirm the save. Check these lines before trying again.".into()),
        })
    }

    pub(super) fn compare(&self, review: &Review) -> bool {
        self.changed(review) || matches!(self.save, Some(Save::TimedOut | Save::Unknown))
    }
}

impl LineAt {
    pub(crate) fn label(&self) -> String {
        self.range.map_or_else(
            || {
                if self.side == DiffSide::Old {
                    format!("Removed line {}", self.line)
                } else {
                    format!("Line {}", self.line)
                }
            },
            protocol::model::CommentRange::label,
        )
    }
}

#[derive(PartialEq)]
pub(super) enum Blocked {
    Plus(usize, usize),
    Edit(CommentId),
}

#[derive(IntoElement)]
pub(super) struct Hint(SharedString);

impl RenderOnce for Hint {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        look::shown_beside(self.0, window, cx)
    }
}

impl Comments {
    pub(super) fn revision(&self, id: Option<&CommentId>, cx: &App) -> Option<Rev> {
        id.and_then(|id| self.review.read(cx).comment(id)).map(|c| c.rev)
    }

    pub fn problem(&self, cx: &App) -> Option<&'static str> {
        let draft = self.draft.as_ref()?;
        if draft.pending() {
            None
        } else if draft.changed(self.review.read(cx)) {
            Some("The saved comment changed")
        } else {
            draft.save.as_ref().map(Save::title)
        }
    }

    pub(super) fn busy(&self, cx: &App) -> bool {
        self.draft.as_ref().is_some_and(Draft::pending) || self.problem(cx).is_some()
    }

    pub(super) fn block(&mut self, at: Blocked, cx: &mut Context<Self>) -> bool {
        if !self.busy(cx) {
            return false;
        }
        self.blocked = Some(at);
        cx.notify();
        true
    }

    pub(super) fn hint(&self, at: &Blocked, cx: &App) -> Option<Hint> {
        if self.blocked.as_ref() != Some(at) {
            return None;
        }
        let draft = self.draft.as_ref()?;
        let position = &draft.position;
        let mut where_at = position.label().to_lowercase();
        if !self.shows(position) {
            where_at.push_str(" in ");
            where_at.push_str(position.path.rsplit('/').next()?);
        }
        let words = if draft.pending() {
            format!("Still saving the comment on {where_at}.")
        } else if draft.changed(self.review.read(cx)) {
            format!("Copy your edit and cancel the draft on {where_at} first.")
        } else {
            format!("Save or cancel the draft on {where_at} first.")
        };
        Some(Hint(words.into()))
    }

    pub(super) fn draft_visible(&self, cx: &App) -> bool {
        self.in_sight
            && self.shown.as_ref().is_some_and(|s| s.viewer.read(cx).shows_annotation(key_of(&Band::Draft), cx))
    }
}
