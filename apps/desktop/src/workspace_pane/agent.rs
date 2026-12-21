use client_ui::model_selection::{Choices, Pick, Picker, SelectionLabel, Target};
use gpui_kit::{AnyElement, App, Context, Entity, Pixels, Window};
use protocol::client::agent_catalog::Resolved;
use protocol::client::sessions::SessionSelect;
use protocol::model::{AgentDescription, AgentKind};
use protocol::prompt::ModelSelection;

use super::WorkspacePane;
use crate::composing::ModelHost;

impl WorkspacePane {
    /// `None` with no chat, for a kind this build can't name, and when the hub refused to describe its agents.
    pub(super) fn agent(&self) -> Option<AgentDescription> {
        let kind = self.session()?.agent;
        self.records.snapshot().agents().of(kind).cloned()
    }

    pub(super) fn queued_model(&self, selection: &ModelSelection) -> SelectionLabel {
        let catalog = self.model_lookup.catalog().ok().flatten();
        let models = catalog.as_ref().and_then(|catalog| {
            let provider = &self.workspace().provider;
            let resolved = match self.session() {
                Some(chat) if chat.agent == selection.agent => catalog.for_session(chat, provider),
                _ => catalog.for_new_chat(selection.agent, provider),
            };
            match resolved {
                Resolved::Ready { models, .. } => Some(models),
                _ => None,
            }
        });
        SelectionLabel::new(selection, models, catalog.as_ref().and_then(|c| c.preferences.as_ref()))
    }

    pub(super) fn queue_hint(&self, cx: &App) -> Option<String> {
        let chat = self.session().filter(|s| s.status.in_turn())?;
        let running = ModelSelection::execution(chat);
        let next = chat.composer_selection();
        if running == next {
            return None;
        }
        let describe = |selection: &ModelSelection| {
            let title = self.queued_model(selection).title();
            if running.agent == next.agent {
                return title;
            }
            let records = self.records.snapshot();
            let agent = records.agents().of(selection.agent).map_or(selection.agent.as_str(), |a| &a.name);
            format!("{title} in {agent}")
        };
        let key = if cx.platform_info().is_mac() { "Cmd-Enter" } else { "Ctrl-Enter" };
        Some(format!("This turn is using {}. {key} queues your prompt with {}.", describe(&running), describe(&next)))
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        self.model_lookup.status_for_session(&self.linked, session, &self.workspace().provider, cx)
    }

    /// One without a description isn't asked, since it may not.
    pub(super) fn compacts(&self) -> bool {
        self.session().and_then(|s| s.agent_capabilities.as_ref()).map_or_else(
            || self.agent().is_some_and(|agent| agent.compacts()),
            |run| run.claims.context.compaction.is_some(),
        )
    }

    pub(super) fn new_chat_agent(&self) -> AgentKind {
        self.records.snapshot().agents().for_new_chat()
    }

    /// It changes only with a new connection.
    pub(super) fn pass_on_agents(&self, cx: &mut Context<Self>) {
        let held = self.records.snapshot();
        for session in self.sessions() {
            if let Some((transcript, _)) = self.chats.get(&session.id).and_then(|chat| chat.transcript.as_ref()) {
                let agent = held.agents().of(session.agent);
                transcript.update(cx, |t, cx| t.set_agent(agent, cx));
            }
        }
    }
}

impl ModelHost for WorkspacePane {
    const TARGET: Target = Target::Chat;

    fn picker(&self) -> Option<&Entity<Picker>> {
        self.model_picker.as_ref()
    }

    fn set_picker(&mut self, picker: Option<Entity<Picker>>) {
        self.model_picker = picker;
    }

    fn field(&self) -> &client_ui::MessageEditor {
        &self.composer
    }

    fn models_hub(&self) -> &client_core::Hub {
        &self.linked
    }

    fn manage(&self, cx: &mut Context<Self>) {
        cx.emit(super::PaneEvent::ManageModels);
    }

    fn picker_width(&self, window: &Window, cx: &App) -> Pixels {
        use crate::sides::Side;
        let mut width = window.viewport_size().width - look::Space::Large.size() * 2.0;
        for side in [Side::Left, Side::Right] {
            if !side.over(cx) && (side == Side::Left || self.diff.is_some()) {
                width -= side.shown(cx).unwrap_or_default();
            }
        }
        width
    }

    fn reveal_levels(&mut self, cx: &mut Context<Self>) {
        self.level_preview = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(look::motion::REST).await;
            let _ = this.update(cx, |pane, cx| {
                pane.level_preview = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn showing_levels(&self) -> bool {
        self.level_preview.is_some()
    }

    fn switching_note(&self, cx: &App) -> Option<String> {
        crate::prompt_cache::switching_note(self.shown.all(), self.session()?, look::now_ms(cx))
    }

    fn choices(&self, cx: &App) -> Choices {
        let Some(s) = self.session() else { return Choices::waiting(None) };
        let current = Some(s.composer_selection());
        let Ok(Some(catalog)) = self.model_lookup.catalog() else { return Choices::waiting(current) };
        let records = self.records.snapshot();
        let signed_out = records.agents_needing_login(look::now_ms(cx));
        Choices::new(catalog, &self.workspace().provider, Some(s), current, |kind| {
            records.agents().of(kind).is_some_and(|a| {
                kind == s.agent || (a.capabilities.conversation.handoff.is_some() && !signed_out.contains(&kind))
            })
        })
    }

    fn apply(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let Some(s) = self.session() else { return };
        if self.hub == super::composer::Hub::Away || self.selecting_model() {
            return;
        }
        let choice = pick.selection;
        self.choose(
            SessionSelect {
                id: s.id.clone(),
                agent: choice.agent,
                model: Some(choice.model),
                effort: Some(choice.effort),
                speed: Some(choice.speed),
                level_id: pick.level_id,
            },
            cx,
        );
    }
}
