//! The hub selects the source. Every picker on the connection reads the same dynamic catalog.

use client_core::records::Snapshot;
use client_core::{ClientError, Hub, ListWatch, Round};
use gpui_kit::{AnyElement, Context, IntoElement as _, Task};
use protocol::capability::settings::ModelCatalog;
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::client::agent_catalog::{Catalog, Choices};
use protocol::model::{AccountId, AgentDescription, ModelListKey, ModelLookup, Rev, Session};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelCheck {
    Follow,
    /// Reopening a retained dialog is fresh demand. The hub decides whether the catalog needs refreshing.
    Open,
    Retry,
}

#[derive(Default)]
pub struct FollowedModels {
    asked: Option<ModelsFor>,
    account: Option<AccountId>,
    answer: Option<Result<(ModelListKey, Rev), String>>,
    watching: Option<(ListWatch<Catalog>, Task<()>)>,
    generation: u64,
    round: Option<Round>,
}

impl FollowedModels {
    pub fn reset(&mut self) {
        self.generation += 1;
        self.asked = None;
        self.account = None;
        self.answer = None;
    }

    pub fn follow<T: 'static>(
        &mut self,
        hub: &Hub,
        agent: Option<&AgentDescription>,
        target: ModelTarget,
        check: ModelCheck,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        let round = hub.round();
        if self.round != Some(round) {
            self.reset();
            self.watching = None;
            self.round = Some(round);
        }
        let Some(agent) = agent.filter(|agent| agent.discovers_models()) else {
            self.reset();
            return;
        };
        let Some(feed) = hub.records().filter(|_| hub.caught_up()) else { return };
        let request = ModelsFor { agent: agent.kind, target, again: false };
        let same = self.asked.as_ref() == Some(&request);
        let gone = self.withdrawn(&feed.snapshot());
        let again = check == ModelCheck::Retry;
        if !same || gone || again {
            self.answer = None;
        } else if check == ModelCheck::Follow || self.answer.is_none() {
            return;
        }
        self.asked = Some(request.clone());
        if self.watching.is_none() || again {
            match hub.watch_models(again) {
                Ok(Some(watch)) => self.observe(watch, hub.clone(), cx, lookup),
                Ok(None) => {}
                Err(e) => {
                    self.answer = Some(Err(e.to_string()));
                    return;
                }
            }
        }
        self.request(hub, ModelsFor { again, ..request }, cx, lookup);
    }

    fn observe<T: 'static>(
        &mut self,
        watch: ListWatch<Catalog>,
        hub: Hub,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        let changed = watch.changed().clone();
        let task = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                let updated = this.update(cx, |owner, cx| {
                    let state = lookup(owner);
                    // A still-open picker needs the replacement source after withdrawal.
                    // Never repeat an explicit Retry or use the old connection's demand.
                    if state.round == Some(hub.round())
                        && hub.caught_up()
                        && let Some(request) = state.asked.clone()
                        && let Some(feed) = hub.records()
                        && state.withdrawn(&feed.snapshot())
                    {
                        state.answer = None;
                        state.request(&hub, request, cx, lookup);
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        });
        self.watching = Some((watch, task));
    }

    fn request<T: 'static>(
        &mut self,
        hub: &Hub,
        request: ModelsFor,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        self.generation += 1;
        let generation = self.generation;
        let Some(round) = self.round else { return };
        let reading = hub.request_models(round, request);
        let hub = hub.clone();
        cx.spawn(async move |this, cx| {
            let answer = reading.recv().await.map_err(|e| e.to_string());
            let _ = this.update(cx, |owner, cx| {
                let state = lookup(owner);
                if state.generation == generation
                    && hub.round() == round
                    && let Some(feed) = hub.records()
                {
                    state.received(answer, &feed.snapshot());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn received(&mut self, answer: Result<(ModelListKey, Rev), String>, records: &Snapshot) {
        self.answer = Some(answer);
        let reassigned = matches!(&self.answer, Some(Ok((key, _))) if self.account.is_some() && key.account() != self.account.as_ref());
        if reassigned || self.withdrawn(records) {
            self.answer = Some(Err("The list of models changed".into()));
        }
    }

    fn withdrawn(&self, records: &Snapshot) -> bool {
        let Some(Ok((key, revision))) = &self.answer else { return false };
        let Some((watch, _)) = &self.watching else { return records.list_of_models(key).is_none() };
        matches!(watch.current(), Ok(Some(list)) if list.fresh && list.value.selected(key, *revision).is_none())
    }

    pub fn follow_chat<T: 'static>(
        &mut self,
        hub: &Hub,
        records: &Snapshot,
        session: &Session,
        again: bool,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        // Identifying the machine's login keeps the same source. A reassignment
        // invalidates even a request whose reply hasn't supplied a key yet.
        if self.account.as_ref() != session.hub_account() {
            self.reset();
        }
        let check = if again { ModelCheck::Retry } else { ModelCheck::Follow };
        let target = ModelTarget::Session(session.id.clone());
        self.follow(hub, records.agents().of(session.agent), target, check, cx, lookup);
        self.account = session.hub_account().cloned();
    }

    pub fn chat_agent(&self, records: &Snapshot, session: &Session) -> Option<AgentDescription> {
        let base = records.agents().of(session.agent)?;
        if base.discovers_models()
            && (self.account.as_ref() != session.hub_account()
                || !matches!(&self.asked, Some(ModelsFor { target: ModelTarget::Session(id), .. }) if id == &session.id))
        {
            return None;
        }
        self.description(base, records)
    }

    fn read<T>(&self, records: &Snapshot, use_catalog: impl FnOnce(&ModelCatalog) -> T) -> Result<Option<T>, String> {
        let Some(answer) = &self.answer else { return Ok(None) };
        let (key, revision) = answer.as_ref().map_err(Clone::clone)?;
        let current;
        let (catalog, failure) = if let Some((watch, _)) = &self.watching {
            current = watch
                .current()
                .map_err(|e| ClientError::from(e).to_string())?
                .filter(|list| list.fresh)
                .ok_or("Models unavailable")?;
            let Some(entry) = current.value.selected(key, *revision) else { return Ok(None) };
            let failure = match &entry.choices {
                Choices::Failed { message, .. } => Some(message),
                Choices::Ready(_) | Choices::Refreshing { .. } => None,
            };
            (entry.choices.catalog(), failure)
        } else {
            // Goes at client protocol 7. Only 6 applies the reply and observations to the feed.
            let Some(list) = records.list_of_models(key) else { return Ok(None) };
            let failure = match list.lookup {
                ModelLookup::Failed { message } => Some(message),
                ModelLookup::Asking | ModelLookup::Answered | ModelLookup::Unknown => None,
            };
            (list.catalog, failure)
        };
        match (catalog, failure) {
            (Some(catalog), _) if !catalog.offered.is_empty() => Ok(Some(use_catalog(catalog))),
            (_, Some(message)) => Err(message.clone()),
            (Some(_), _) => Err("This login offers no models".into()),
            (None, _) => Ok(None),
        }
    }

    pub fn description(&self, base: &AgentDescription, records: &Snapshot) -> Option<AgentDescription> {
        if !base.discovers_models() {
            return Some(base.clone());
        }
        if self.asked.as_ref()?.agent != base.kind {
            return None;
        }
        self.read(records, |catalog| base.clone().with_catalog(catalog.clone())).ok()?
    }

    pub fn waiting(&self, records: &Snapshot) -> bool {
        self.asked.is_some() && matches!(self.read(records, |_| ()), Ok(None))
    }

    pub fn status<T: 'static>(
        &self,
        records: &Snapshot,
        cx: &mut Context<T>,
        retry: fn(&mut T, &mut Context<T>),
    ) -> Option<AnyElement> {
        self.asked.as_ref()?;
        let (label, waiting) = match self.read(records, |_| ()) {
            Ok(Some(())) => return None,
            Ok(None) => ("Loading models…".to_owned(), true),
            Err(e) => (format!("{e} · Retry"), false),
        };
        let button = look::button("load-models", look::ButtonKind::Borderless, look::ControlSize::Small, label);
        Some(button.off(waiting).on_click(cx.listener(move |owner, _, _, cx| retry(owner, cx))).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use protocol::model::{ModelList, Record, Rev};

    use super::*;

    fn holding(lists: &[&ModelList]) -> Snapshot {
        let mut held = HubRecords::default();
        for list in lists {
            held.apply_record(Record::ModelList((*list).clone()));
        }
        held.snapshot()
    }

    fn list(rev: u64, lookup: ModelLookup) -> ModelList {
        let key = ModelListKey::Preflight {
            repository: None,
            agent: protocol::model::AgentKind::Codex,
            project: "r".into(),
            provider: "local".into(),
            account: None,
            cli_version: None,
        };
        ModelList { key, lookup, rev: Rev::new(rev) }
    }

    #[test]
    fn the_list_answered_is_read_from_the_records() {
        let asked = ModelsFor {
            agent: protocol::model::AgentKind::Codex,
            target: ModelTarget::Project("r".into()),
            again: false,
        };
        let mut lookup = FollowedModels { asked: Some(asked), ..FollowedModels::default() };
        let asking = list(2, ModelLookup::Asking);
        let failed = list(3, ModelLookup::Failed { message: "logged out".into() });

        lookup.received(Ok((asking.key.clone(), asking.rev)), &holding(&[&asking]));
        assert!(lookup.waiting(&holding(&[])) && lookup.waiting(&holding(&[&asking])), "nothing is listed yet");
        assert_eq!(lookup.read(&holding(&[&failed]), |_| ()).err().as_deref(), Some("logged out"));
        assert!(!lookup.waiting(&holding(&[&failed])));

        let removed = holding(&[]);
        lookup.received(Ok((asking.key, asking.rev)), &removed);
        assert!(lookup.read(&removed, |_| ()).is_err(), "Retry when the list was removed before the reply arrived");
        assert!(!lookup.waiting(&removed));
    }
}
