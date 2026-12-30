use client_core::refusals::worded;
use client_ui::model_selection::{Choices, Pick, Picker, SelectionLabel, Target};
use gpui_kit::{AnyElement, App, Context, Entity, Pixels, Window};
use protocol::client::agent_catalog::Resolved;
use protocol::client::chat_controls::{ChatControlsClient, ModelPick, Sending};
use protocol::client::prompts::PromptRefusal;
use protocol::model::{AgentDescription, ChatId};
use protocol::prompt::ModelSelection;

use super::{PaneEvent, WorkspacePane};
use crate::composing::ModelHost;

impl WorkspacePane {
    fn choose(&mut self, id: ChatId, pick: ModelPick, cx: &mut Context<Self>) {
        self.held(&id).settings.selecting = true;
        cx.notify();
        let round = self.round;
        let switching = self.linked.send(|api: ChatControlsClient| api.choose_model(id.clone(), pick));
        cx.spawn(async move |this, cx| {
            let changed = worded("change that", switching.await);
            let _ = this.update(cx, |pane, cx| {
                if pane.round == round
                    && let Some(chat) = pane.chats.get_mut(&id)
                    && let Err(message) = chat.settings.picked(changed)
                {
                    cx.emit(PaneEvent::Error(message));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `None` with no chat, for a kind this build can't name, and when the hub refused to describe its agents.
    pub(super) fn agent(&self) -> Option<AgentDescription> {
        let kind = self.controls()?.agent.selection.agent;
        self.records.snapshot().agents().of(kind).cloned()
    }

    pub(super) fn queued_model(&self, selection: &ModelSelection) -> SelectionLabel {
        let catalog = self.reads.tabs.as_ref().and_then(|tabs| tabs.models.catalog().ok().flatten());
        let models = catalog.as_ref().and_then(|catalog| {
            let provider = &self.workspace().provider;
            let resolved = match self.controls() {
                Some(chat) if chat.agent.selection.agent == selection.agent => catalog.for_chat(chat, provider),
                _ => catalog.for_new_chat(selection.agent, provider),
            };
            match resolved {
                Resolved::Ready { models, .. } => Some(models),
                _ => None,
            }
        });
        SelectionLabel::new(selection, models, catalog.as_ref().and_then(|c| c.preferences.as_ref()))
    }

    /// What Enter would do, where that isn't plain, or how a Stop is going.
    pub(super) fn sending_hint(&self, cx: &App) -> Option<String> {
        let chat = self.controls()?;
        let next = chat.composer_selection();
        let waits = match chat.sending(&next) {
            Sending::Joins | Sending::Starts => return None,
            Sending::Waits => true,
            Sending::Refused(PromptRefusal::Stopping) => return client_core::chat_waits::of_stop(chat),
            Sending::Refused(PromptRefusal::AgentBusy) => false,
            Sending::Refused(why) => return Some(why.to_string()),
        };
        let running = &chat.agent.selection;
        // The transcript says what a prompt with the turn's own choice waits for.
        if !chat.in_turn() || *running == next {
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
        let (running, next) = (describe(running), describe(&next));
        if waits {
            return Some(format!("This turn is using {running}. Your prompt waits for it to end, then uses {next}."));
        }
        let key = if cx.platform_info().is_mac() { "Cmd-Enter" } else { "Ctrl-Enter" };
        Some(format!("This turn is using {running}. {key} queues your prompt with {next}."))
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.controls()?;
        self.reads.tabs.as_ref()?.models.status_for_chat(&self.linked, chat, &self.workspace().provider, cx)
    }

    /// One without a description isn't asked, since it may not.
    pub(super) fn compacts(&self) -> bool {
        self.controls().and_then(|s| s.agent.capabilities.as_ref()).map_or_else(
            || self.agent().is_some_and(|agent| agent.compacts()),
            |run| run.claims.context.compaction.is_some(),
        )
    }
}

impl ModelHost for WorkspacePane {
    fn model_target(&self) -> Target {
        Target::Chat
    }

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

    fn manage(&self, level: Option<protocol::model_scale::ScaleLevelId>, cx: &mut Context<Self>) {
        if let Some(chat) = self.controls() {
            cx.emit(super::PaneEvent::ManageModels(chat.id.clone(), level));
        }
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
        crate::prompt_cache::switching_note(self.shown.all(), self.chat()?, look::now_ms(cx))
    }

    fn choices(&self, _cx: &App) -> Choices {
        let Some(s) = self.controls() else { return Choices::waiting(None) };
        let Some(catalog) = self.reads.tabs.as_ref().and_then(|tabs| tabs.models.catalog().ok().flatten()) else {
            return Choices::waiting(Some(s.composer_selection()));
        };
        Choices::for_chat(catalog, &self.workspace().provider, s, &self.records.snapshot())
    }

    fn reset_model(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.controls() else { return };
        if self.hub == super::composer::Hub::Away
            || self.selecting_model()
            || chat.composer_selection() == chat.agent.selection
        {
            return;
        }
        self.choose(chat.id.clone(), ModelPick::new(chat.agent.selection.clone(), None), cx);
        self.reveal_levels(cx);
    }

    fn apply(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let Some(s) = self.controls() else { return };
        if self.hub == super::composer::Hub::Away || self.selecting_model() {
            return;
        }
        self.choose(s.id.clone(), ModelPick::new(pick.selection, pick.level_id), cx);
    }
}
