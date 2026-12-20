//! Watches the hub's unified `AgentCatalog` and resolves models synchronously for a new chat or session.

use std::sync::Arc;

use client_core::{ClientError, Hub, ListWatch};
use gpui_kit::{AnyElement, Context, IntoElement as _, Task};
use protocol::client::agent_catalog::{Catalog, Resolved};
use protocol::model::{AgentKind, ModelListKey, ProviderName, Session};

#[derive(Default)]
pub struct FollowedModels {
    watching: Option<(ListWatch<Catalog>, Task<()>)>,
}

impl FollowedModels {
    /// Subscribes to the hub's shared `AgentCatalog` if not already watching. Survives reconnects automatically.
    pub fn watch<T: 'static>(&mut self, hub: &Hub, cx: &mut Context<T>) {
        if self.watching.is_some() {
            return;
        }
        let watch = hub.watch_catalog();
        let changed = watch.changed().clone();
        let task = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        self.watching = Some((watch, task));
    }

    /// Current fresh catalog snapshot, `Ok(None)` while waiting for the first snapshot or reconnecting, or `Err` if
    /// the subscription itself failed.
    pub fn catalog(&self) -> Result<Option<Arc<Catalog>>, String> {
        let Some((watch, _)) = &self.watching else { return Ok(None) };
        match watch.current() {
            Ok(published) => Ok(published.filter(|list| list.fresh).map(|list| list.value)),
            Err(error) => {
                let error = ClientError::from(error);
                if error.is_unsupported() { Ok(None) } else { Err(error.to_string()) }
            }
        }
    }

    pub fn refresh<T: 'static>(hub: &Hub, key: ModelListKey, cx: &mut Context<T>) {
        let reply = hub.refresh_models(key);
        cx.spawn(async move |this, cx| {
            let _ = reply.recv().await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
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
            Err(message) => Some(retry_subscription(hub, &message, cx)),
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
            Err(message) => Some(retry_subscription(hub, &message, cx)),
        }
    }
}

fn retry_subscription<T: 'static>(hub: &Hub, message: &str, cx: &mut Context<T>) -> AnyElement {
    let hub = hub.clone();
    let label = format!("{message} · Retry");
    look::button("load-models", look::ButtonKind::Borderless, look::ControlSize::Small, label)
        .on_click(cx.listener(move |_, _, _, cx| {
            hub.retry_catalog();
            cx.notify();
        }))
        .into_any_element()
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
