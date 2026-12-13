//! The hub holds each list of models and announces each change of it, so this only asks which list applies and
//! follows that one in the records.

use client_core::records::{ListOfModels, Snapshot};
use client_core::{Hub, Round};
use gpui_kit::{AnyElement, Context, IntoElement as _};
use protocol::client::admin::{ModelTarget, ModelsFor};
use protocol::model::{AgentDescription, ModelListKey, ModelLookup, Session};

#[derive(Default)]
pub struct FollowedModels {
    /// What was last asked for, so the same isn't asked again while the hub holds its list.
    asked: Option<ModelsFor>,
    /// The list itself is read from the records, which take in the reply's copy before the reply comes back.
    answer: Option<Result<ModelListKey, String>>,
    /// The records have held the list since it was answered, so its going is the hub letting go of it.
    seen: bool,
    /// Counts what's asked, so an answer to what was asked before isn't taken.
    generation: u64,
    /// A new round forgets what was asked, since a new connection's hub may hold other lists, and what was asked may
    /// have been lost with the one before.
    round: Option<Round>,
}

impl FollowedModels {
    pub fn reset(&mut self) {
        self.generation += 1;
        (self.asked, self.answer, self.seen) = (None, None, false);
    }

    /// Asks the hub when `target` is another than the one followed, when the hub has let go of it, or `again`, as Retry
    /// does. Nothing is asked for an agent that doesn't discover its models.
    #[expect(clippy::too_many_arguments, reason = "what's asked, where it's held, and where the answer goes")]
    pub fn follow<T: 'static>(
        &mut self,
        hub: &Hub,
        agent: Option<&AgentDescription>,
        target: ModelTarget,
        records: &Snapshot,
        again: bool,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        let round = hub.round();
        if self.round.replace(round).is_some_and(|before| before != round) {
            self.reset();
        }
        let held = self.held(records);
        let Some(agent) = agent.filter(|agent| agent.discovers_models()) else {
            if self.asked.is_some() {
                self.reset();
            }
            return;
        };
        let request = ModelsFor { agent: agent.kind, target, again: false };
        self.seen |= held.is_some();
        let gone = self.seen && held.is_none();
        if self.asked.as_ref() == Some(&request) && !gone && !again {
            return;
        }
        self.reset();
        let generation = self.generation;
        self.asked = Some(request.clone());
        let reading = hub.ask(ModelsFor { again, ..request });
        cx.spawn(async move |this, cx| {
            let answer = reading.recv().await.map(|list| list.key).map_err(|e| e.to_string());
            let _ = this.update(cx, |owner, cx| {
                let state = lookup(owner);
                if state.generation == generation {
                    state.answer = Some(answer);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Follows the model list for the chat shown, called whenever the chat shown changes, or what the hub holds of it
    /// does, such as its login.
    pub fn follow_chat<T: 'static>(
        &mut self,
        hub: &Hub,
        records: &Snapshot,
        session: &Session,
        again: bool,
        cx: &mut Context<T>,
        lookup: fn(&mut T) -> &mut Self,
    ) {
        let (agent, target) = (records.agents().of(session.agent), ModelTarget::Session(session.id.clone()));
        // The machine's login has no account in the list key, even after the worker identifies it for the chat.
        if let Some(account) = session.hub_account()
            && self.key().is_some_and(|key| key.account.as_ref() != Some(account))
        {
            self.reset();
        }
        self.follow(hub, agent, target, records, again, cx, lookup);
    }

    pub fn chat_agent(&self, records: &Snapshot, session: &Session) -> Option<AgentDescription> {
        self.description(records.agents().of(session.agent)?, records)
    }

    fn held<'a>(&self, records: &'a Snapshot) -> Option<ListOfModels<'a>> {
        records.list_of_models(self.key()?)
    }

    pub fn key(&self) -> Option<&ModelListKey> {
        self.answer.as_ref()?.as_ref().ok()
    }

    /// `base` itself for an agent that doesn't discover its models, and otherwise `base` with the list's models, once
    /// the agent has given some.
    pub fn description(&self, base: &AgentDescription, records: &Snapshot) -> Option<AgentDescription> {
        if !base.discovers_models() {
            return Some(base.clone());
        }
        let catalog = self.held(records)?.catalog.filter(|catalog| !catalog.offered.is_empty())?;
        Some(base.clone().with_catalog(catalog.clone()))
    }

    pub fn waiting(&self, records: &Snapshot) -> bool {
        let unlisted = self.held(records).is_none_or(|list| list.catalog.is_none());
        self.asked.is_some() && self.failed(records).is_none() && unlisted
    }

    fn failed<'a>(&'a self, records: &'a Snapshot) -> Option<&'a str> {
        let list = match self.answer.as_ref()? {
            Err(refused) => return Some(refused),
            Ok(_) => self.held(records)?,
        };
        match (list.catalog, list.lookup) {
            (Some(catalog), _) if !catalog.offered.is_empty() => None,
            (_, ModelLookup::Failed { message }) => Some(message),
            (Some(_), _) => Some("This login offers no models"),
            (None, _) => None,
        }
    }

    pub fn status<T: 'static>(
        &self,
        records: &Snapshot,
        cx: &mut Context<T>,
        retry: fn(&mut T, &mut Context<T>),
    ) -> Option<AnyElement> {
        let error = self.failed(records);
        if error.is_none() && !self.waiting(records) {
            return None;
        }
        let label = error.map_or_else(|| "Loading models…".to_owned(), |e| format!("{e} · Retry"));
        let button = look::button("load-models", look::ButtonKind::Borderless, look::ControlSize::Small, label);
        Some(
            button
                .off(error.is_none())
                .on_click(cx.listener(move |owner, _, _, cx| retry(owner, cx)))
                .into_any_element(),
        )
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
        let key = ModelListKey {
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
        let answer = Some(Ok(list(1, ModelLookup::Asking).key));
        let lookup = FollowedModels { asked: Some(asked), answer, ..FollowedModels::default() };
        let asking = list(2, ModelLookup::Asking);
        let failed = list(3, ModelLookup::Failed { message: "logged out".into() });

        assert!(lookup.waiting(&holding(&[])) && lookup.waiting(&holding(&[&asking])), "nothing is listed yet");
        assert_eq!(lookup.failed(&holding(&[&failed])), Some("logged out"));
        assert!(!lookup.waiting(&holding(&[&failed])));
    }
}
