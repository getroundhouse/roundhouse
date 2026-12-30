use gpui_kit::Context;
use protocol::model::Observed;

use super::{PaneEvent, WorkspacePane, pushing};
use crate::pull_request::{Action, Ask, Lookup};
use crate::warnings::Warning;

impl WorkspacePane {
    pub fn create_pull_request(&mut self, cx: &mut Context<Self>) {
        self.ask(Ask::CreatePr, cx);
    }

    pub(crate) fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Ask(ask) => self.ask(ask, cx),
            Action::Archive => cx.emit(PaneEvent::Archive(self.workspace().id.clone(), false)),
            Action::OpenGit => cx.emit(PaneEvent::OpenGit),
        }
    }

    /// Shows the chat, so the agent can be seen taking it up.
    fn ask(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let prompt = ask.prompt(self.base());
        self.show_chat(cx);
        if let Some(transcript) = self.transcript() {
            transcript.update(cx, |t, cx| t.send_prompt(prompt, cx));
        }
    }

    /// The branch the pull request goes into, or the one the workspace started from while there's none to say.
    fn base(&self) -> &str {
        if let Some(pr) = self.pull_request().pull_request() {
            return pr.summary.base_branch.as_str();
        }
        let from = self.detail().and_then(|detail| detail.base_ref.as_deref()).unwrap_or("the default branch");
        from.trim_prefix("origin/")
    }

    pub fn pull_request(&self) -> Lookup<'_> {
        let (records, id) = (self.shown.all(), &self.workspace().id);
        Lookup::of(records.workspace_pull_request(id), records.workspace_repository_unseen(id))
    }

    pub(super) fn warning(&self, push: Option<pushing::Said>) -> Option<Warning> {
        let unseen = match self.shown.all().workspace_repository_unseen(&self.workspace().id) {
            Observed::Current { value } | Observed::AsOf { value, .. } => value.as_ref(),
            Observed::NotKnown | Observed::Unknown => None,
        };
        match push {
            Some(pushing::Said { wrong, then, install_at }) => Some(Warning::blocked(wrong, then, install_at, unseen)),
            None => unseen.map(Warning::unseen),
        }
    }
}
