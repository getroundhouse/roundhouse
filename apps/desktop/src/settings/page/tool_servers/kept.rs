use client_core::records::Snapshot;
use client_core::tool_server_edits::{NameConflict, name_conflict};
use gpui_kit::{App, Context, Entity, Window};
use protocol::client::tool_servers::ToolServerRemove;
use protocol::model::{Project, ToolServer, ToolServerId};

use super::form::Form;
use super::{Asking, words};
use crate::asking::{self, Question};
use crate::tool_sign_in::ToolSigningIn;

pub(super) struct Kept {
    pub(super) signing_in: Entity<ToolSigningIn>,
    pub(super) asking: Option<Asking>,
    pub(super) project: Project,
    pub(super) records: Snapshot,
    pub(super) form: Option<Form>,
    pub(super) oauth: super::oauth::OAuth,
    failed: Option<(ToolServerId, String)>,
}

impl Kept {
    pub(super) fn new(
        signing_in: Entity<ToolSigningIn>,
        project: Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&signing_in, window, |kept, _, window, cx| kept.follow_sign_in(window, cx)).detach();
        cx.defer_in(window, Self::follow_sign_in);
        Self {
            signing_in,
            asking: None,
            project,
            records: Snapshot::default(),
            form: None,
            oauth: super::oauth::OAuth::default(),
            failed: None,
        }
    }

    pub(super) fn supported(&self) -> bool {
        self.project.tool_servers.is_some() && self.records.hub_settings().is_some_and(|s| s.project_tool_servers)
    }

    pub(super) fn can_ask(&self) -> bool {
        self.supported() && self.asking.is_some()
    }

    pub(super) fn conflict(&self, form: &Form, cx: &App) -> Option<NameConflict> {
        let names = self
            .records
            .tool_servers_in(&self.project)
            .filter(|server| form.had().is_none_or(|was| was.id != server.id))
            .map(|server| &server.name);
        name_conflict(&form.name.value(cx), names)
    }

    pub(super) fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.take().is_some() {
            self.oauth.reset();
            look::close_dialog(window, cx);
            cx.notify();
        }
    }

    pub(super) fn failed(&self, id: &ToolServerId) -> Option<&str> {
        self.failed.as_ref().filter(|(server, _)| server == id).map(|(_, said)| said.as_str())
    }

    pub(super) fn ask_to_remove(&mut self, server: &ToolServer, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let asked = Question {
            id: "remove-mcp-server",
            title: format!("Remove {} from {}?", server.name, self.project.name).into(),
            says: words::remove_says(&server.auth).into(),
            keep: "Cancel",
            act: "Remove server",
            removes: true,
        };
        let (id, this) = (server.id.clone(), cx.weak_entity());
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.remove(id.clone(), cx));
        });
    }

    fn remove(&mut self, id: ToolServerId, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((id, words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        let asked = id.clone();
        let answer = asking.hub.ask(ToolServerRemove { id: asked });
        cx.spawn(async move |this, cx| {
            // One that's gone already is as good as removed.
            let answer = answer.recv().await.map(drop).or_else(|e| if e.is_not_found() { Ok(()) } else { Err(e) });
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = answer {
                    this.failed = Some((id, words::couldnt("remove it", &e)));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
