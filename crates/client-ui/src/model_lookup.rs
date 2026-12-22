//! Watches the hub's unified `AgentCatalog` and resolves models synchronously for a new chat or session.

use std::sync::Arc;

use client_core::{Agents, ClientError, Hub};
use gpui_kit::{AnyElement, Context, IntoElement as _};
use protocol::client::agent_catalog::{AgentCatalogClient, Catalog, Resolved};
use protocol::model::{AgentDescription, AgentKind, ModelListKey, ProviderName, Session};

use crate::SubscriptionHandle;

pub struct FollowedModels(SubscriptionHandle<Catalog>);

impl FollowedModels {
    /// Follows the hub's shared `AgentCatalog`, over every connection.
    pub fn new<T: 'static>(hub: &Hub, cx: &mut Context<T>) -> Self {
        Self(SubscriptionHandle::new(hub, |api: AgentCatalogClient| api.current(), cx))
    }

    /// Current fresh catalog snapshot, `Ok(None)` while waiting for the first snapshot or reconnecting, or `Err` if
    /// the subscription itself failed.
    pub fn catalog(&self) -> Result<Option<Arc<Catalog>>, String> {
        self.0.fresh().or_else(|error| {
            let error = ClientError::from(error);
            if error.is_unsupported() { Ok(None) } else { Err(error.to_string()) }
        })
    }

    pub fn refresh<T: 'static>(hub: &Hub, key: ModelListKey, cx: &mut Context<T>) {
        let reply = hub.refresh_models(key);
        cx.spawn(async move |this, cx| {
            let _ = reply.recv().await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Last complete catalog received from this hub, including during a same-device reconnect.
    fn latest_catalog(&self) -> Option<Arc<Catalog>> {
        self.0.current().ok()?.map(|list| list.value)
    }

    /// Agents configured for `provider`, falling back to `fallback.named()` on hubs without `AgentCatalog`.
    pub fn available_agents(&self, provider: &ProviderName, fallback: &Agents) -> Vec<AgentDescription> {
        if let Some(catalog) = self.latest_catalog() {
            catalog.available_agents(provider).into_iter().cloned().collect()
        } else {
            fallback.named().cloned().collect()
        }
    }

    /// Agents to offer as separate choices when at least two are configured; empty when there is no choice to make.
    pub fn agents_to_choose(&self, provider: &ProviderName, fallback: &Agents) -> Vec<AgentDescription> {
        let agents = self.available_agents(provider, fallback);
        if agents.len() < 2 { Vec::new() } else { agents }
    }

    /// First configured agent for `provider`, falling back to `fallback.for_new_chat()` when none is known.
    pub fn default_agent(&self, provider: &ProviderName, fallback: &Agents) -> AgentKind {
        self.available_agents(provider, fallback).first().map_or_else(|| fallback.for_new_chat(), |a| a.kind)
    }

    /// Whether `agent` is available on `provider`, treating older hubs without `AgentCatalog` as available.
    pub fn is_agent_available(&self, agent: AgentKind, provider: &ProviderName) -> bool {
        self.latest_catalog().is_none_or(|catalog| catalog.is_agent_available(agent, provider))
    }

    pub fn status_for_new_chat<T: 'static>(
        &self,
        hub: &Hub,
        agent: AgentKind,
        provider: &ProviderName,
        cx: &mut Context<T>,
    ) -> Option<AnyElement> {
        match self.catalog() {
            Ok(Some(catalog)) => status_button(hub, &catalog, agent, catalog.for_new_chat(agent, provider), cx),
            Ok(None) => None,
            Err(message) => Some(self.retry_button(hub, &message, cx)),
        }
    }

    pub fn status_for_session<T: 'static>(
        &self,
        hub: &Hub,
        session: &Session,
        provider: &ProviderName,
        cx: &mut Context<T>,
    ) -> Option<AnyElement> {
        match self.catalog() {
            Ok(Some(catalog)) => status_button(
                hub,
                &catalog,
                session.composer_selection().agent,
                catalog.for_composer(session, provider),
                cx,
            ),
            Ok(None) => None,
            Err(message) => Some(self.retry_button(hub, &message, cx)),
        }
    }

    fn retry_button<T: 'static>(&self, hub: &Hub, message: &str, cx: &mut Context<T>) -> AnyElement {
        let (hub, catalog) = (hub.clone(), self.0.clone());
        let label = format!("{message} · Retry");
        look::button("load-models", look::ButtonKind::Borderless, look::ControlSize::Small, label)
            .on_click(cx.listener(move |_, _, _, cx| {
                hub.retry(&catalog);
                cx.notify();
            }))
            .into_any_element()
    }
}

fn status_button<T: 'static>(
    hub: &Hub,
    catalog: &Catalog,
    agent: AgentKind,
    resolved: Resolved<'_>,
    cx: &mut Context<T>,
) -> Option<AnyElement> {
    let (label, retry_key) = match resolved {
        Resolved::Ready { .. } => return None,
        Resolved::Missing => {
            if catalog.agent(agent).is_some_and(|a| a.capabilities.settings.models.is_some()) {
                ("Loading models…".to_owned(), None)
            } else {
                return None;
            }
        }
        Resolved::Loading { .. } => ("Loading models…".to_owned(), None),
        Resolved::Failed { entry, message, .. } => {
            if entry.key.is_refreshable() {
                (format!("{message} · Retry"), Some(entry.key.clone()))
            } else {
                (message.to_owned(), None)
            }
        }
        Resolved::Empty { entry, .. } => {
            if entry.key.is_refreshable() {
                ("This login offers no models · Retry".to_owned(), Some(entry.key.clone()))
            } else {
                ("This login offers no models".to_owned(), None)
            }
        }
        Resolved::Unavailable { reason, .. } => (reason.to_owned(), None),
    };
    let button = look::button("load-models", look::ButtonKind::Borderless, look::ControlSize::Small, label);
    Some(match retry_key {
        Some(key) => {
            let hub = hub.clone();
            button
                .on_click(cx.listener(move |_, _, _, cx| {
                    FollowedModels::refresh(&hub, key.clone(), cx);
                }))
                .into_any_element()
        }
        None => button.off(true).into_any_element(),
    })
}
