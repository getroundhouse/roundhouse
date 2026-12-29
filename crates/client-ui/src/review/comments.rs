use gpui_kit::Context;
use protocol::client::comments::{CommentAdd, CommentDelete, CommentEdit};
use protocol::model::{CommentDraft, CommentId, DiffComment};

use super::{Review, ReviewEvent};

impl Review {
    pub fn set_comments(&mut self, held: Vec<DiffComment>, cx: &mut Context<Self>) {
        self.deleting.retain(|id| held.iter().any(|c| &c.id == id));
        self.held = held;
        self.show_comments(cx);
    }

    fn show_comments(&mut self, cx: &mut Context<Self>) {
        self.comments = self.held.iter().filter(|c| !self.deleting.contains(&c.id)).cloned().collect();
        cx.notify();
    }

    fn kept(&mut self, id: &CommentId, cx: &mut Context<Self>) {
        self.deleting.remove(id);
        self.show_comments(cx);
    }

    /// The editor that asked owns the outcome, including whether this is still the current draft.
    pub fn save_comment(&self, saving: CommentDraft) -> client_core::Reply<DiffComment> {
        let CommentDraft { editing, path, side, line, range, text } = saving;
        if let Some(id) = editing {
            self.hub.ask_once_kept(CommentEdit { id, text })
        } else {
            let (workspace_id, client_request_id) = (self.workspace_id.clone(), Some(client_core::new_request_id()));
            self.hub.ask_once_kept(CommentAdd { workspace_id, path, side, line, range, text, client_request_id })
        }
    }

    pub fn delete_comment(&mut self, id: CommentId, cx: &mut Context<Self>) {
        self.deleting.insert(id.clone());
        self.show_comments(cx);
        let target = id.clone();
        let deleting = self.hub.ask(CommentDelete { id: target });
        cx.spawn(async move |this, cx| {
            if let Err(e) = deleting.recv().await {
                let _ = this.update(cx, |t, cx| {
                    t.kept(&id, cx);
                    cx.emit(ReviewEvent::Error(client_core::refusals::couldnt("delete that comment", &e)));
                });
            }
        })
        .detach();
    }
}
