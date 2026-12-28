//! A trial: one playing of a scenario, live or replayed, which can span several runs.

use std::fmt;
use std::time::{Duration, Instant};

use protocol::capability::calls::{Call, CallKind, CallOutput};
use protocol::capability::{Capabilities, laws};
use protocol::event::{ContentBlock, EventBody, SessionEvent, TurnOutcome};
use protocol::model::{AgentSessionId, ClientMessageId, ModelName, Place, RunId, Seq};
use serde_json::Value;

use super::scenario::{Against, Failed, Scenario};
use crate::{AgentOutput, ExecutionReport, HandoffOutcome};

#[derive(Debug)]
pub struct Seen {
    pub run: RunId,
    pub at: Instant,
    pub output: AgentOutput,
}

#[derive(Debug, Default)]
pub struct Trial {
    pub seen: Vec<Seen>,
    /// What a hub would have recorded of `seen`.
    pub log: Vec<SessionEvent>,
    pub claims: Vec<(RunId, Capabilities)>,
    pub marks: Vec<(&'static str, Instant)>,
}

pub(super) fn record(log: &mut Vec<SessionEvent>, run: Option<RunId>, body: EventBody) -> Seq {
    let (seq, place) = (Seq::new(log.len() as u64 + 1), Place::default());
    let interaction = protocol::model::InteractionMode::Typing;
    log.push(SessionEvent {
        timing: None,
        answered_by: None,
        session_id: "trial".into(),
        seq,
        ts_ms: 0,
        run,
        subagent: None,
        place,
        interaction,
        body,
        raw: None,
    });
    seq
}

/// What the prompt recorded at `seq` is handed to the agent as.
pub(super) fn prompt_id(seq: Seq) -> ClientMessageId {
    seq.to_string().as_str().into()
}

impl Trial {
    /// Whether the agent said once that it took each prompt, and nothing else came of any.
    pub fn accepted(&self) -> Result<(), String> {
        let outcomes: Vec<_> = self
            .seen
            .iter()
            .filter_map(|seen| match &seen.output {
                AgentOutput::Execution(ExecutionReport::Handoff { prompt, outcome }) => Some((prompt, outcome)),
                AgentOutput::Execution(ExecutionReport::Foreground(_))
                | AgentOutput::Event { .. }
                | AgentOutput::Delta(_)
                | AgentOutput::Retrying(_)
                | AgentOutput::Report(_)
                | AgentOutput::Exited { .. } => None,
            })
            .collect();
        let sent = self.log.iter().filter(|event| matches!(event.body, EventBody::UserPrompt { .. }));
        let accepted = sent.map(|event| prompt_id(event.seq)).eq(outcomes.iter().map(|(prompt, _)| (*prompt).clone()))
            && outcomes.iter().all(|(_, outcome)| matches!(outcome, HandoffOutcome::Accepted { .. }));
        if accepted { Ok(()) } else { Err(format!("the prompts came to {outcomes:?}")) }
    }

    pub fn laws(&self) -> Result<(), String> {
        let none = Capabilities::default();
        let claims = |run: RunId| self.claims.iter().find(|(of, _)| *of == run).map_or(&none, |(_, claims)| claims);
        let breaches = laws::check(&self.log, claims);
        if breaches.is_empty() {
            return Ok(());
        }
        let said = |breach: &laws::Breach| {
            let body = self.log.iter().find(|event| event.seq == breach.seq).map(|event| &event.body);
            format!("{:?} at {body:?}", breach.law)
        };
        Err(breaches.iter().map(said).collect::<Vec<_>>().join("; "))
    }

    pub fn events(&self) -> impl Iterator<Item = &EventBody> {
        self.seen
            .iter()
            .filter_map(|seen| if let AgentOutput::Event { body, .. } = &seen.output { Some(body) } else { None })
    }

    pub fn blocks(&self) -> impl Iterator<Item = &ContentBlock> {
        self.events().flat_map(|event| {
            if let EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } = event {
                blocks.as_slice()
            } else {
                &[]
            }
        })
    }

    pub fn calls(&self, kind: &CallKind) -> Vec<&Call> {
        self.blocks()
            .filter_map(|block| match block {
                ContentBlock::Call { call, .. } => (call.kind() == *kind).then_some(call),
                ContentBlock::Text { .. }
                | ContentBlock::Thinking { .. }
                | ContentBlock::CallResult { .. }
                | ContentBlock::Image { .. }
                | ContentBlock::Unknown => None,
            })
            .collect()
    }

    pub fn results(&self) -> Vec<&str> {
        self.blocks()
            .filter_map(|block| match block {
                ContentBlock::CallResult { output: CallOutput::Command(command), .. } => Some(command.output.as_str()),
                ContentBlock::CallResult { output: CallOutput::Words { text }, .. } => Some(text.as_str()),
                ContentBlock::Text { .. }
                | ContentBlock::Thinking { .. }
                | ContentBlock::Call { .. }
                | ContentBlock::CallResult { .. }
                | ContentBlock::Image { .. }
                | ContentBlock::Unknown => None,
            })
            .collect()
    }

    pub fn conversations(&self) -> Vec<Option<&AgentSessionId>> {
        let inits = self.events().filter_map(|event| {
            if let EventBody::AgentInit { agent_session_id, .. } = event {
                Some(agent_session_id.as_ref())
            } else {
                None
            }
        });
        inits.collect()
    }

    pub fn results_of_turns(&self) -> Vec<Option<&str>> {
        let ends = self.events().filter_map(|event| {
            if let EventBody::TurnEnded { result, .. } = event { Some(result.as_deref()) } else { None }
        });
        ends.collect()
    }

    pub fn between(&self, from: &str, to: &str) -> Option<Duration> {
        let at = |name: &str| self.marks.iter().find(|(marked, _)| *marked == name).map(|(_, at)| *at);
        Some(at(to)?.saturating_duration_since(at(from)?))
    }

    pub fn models(&self) -> Vec<&ModelName> {
        let mut models = Vec::new();
        for event in self.events() {
            if let EventBody::TurnEnded { models: used, .. } = event {
                for model in used {
                    if !models.contains(&model) {
                        models.push(model);
                    }
                }
            }
        }
        models
    }

    pub fn outcomes(&self) -> Vec<TurnOutcome> {
        self.events()
            .filter_map(|event| if let EventBody::TurnEnded { outcome, .. } = event { Some(*outcome) } else { None })
            .collect()
    }

    pub fn cost_usd(&self) -> Option<f64> {
        self.events()
            .filter_map(|event| if let EventBody::TurnEnded { cost_usd, .. } = event { *cost_usd } else { None })
            .last()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Played {
    Live(Against),
    Replayed,
}

impl fmt::Display for Played {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Played::Live(against) => write!(f, "{against}"),
            Played::Replayed => f.write_str("replayed"),
        }
    }
}

pub struct Live {
    pub report: Report,
    /// `None` on the real model, whose capture says what the account is and has used.
    pub fixture: Option<String>,
    pub requests: Vec<Value>,
}

pub struct Report {
    pub scenario: &'static str,
    pub played: Played,
    /// The scenario's checks don't run once a step has failed.
    pub failed_step: Option<String>,
    pub checks: Vec<(&'static str, Result<(), String>)>,
    pub seconds: f64,
    pub cost_usd: Option<f64>,
}

impl Report {
    /// `also` holds the checks the agent's binding makes of every trial played as `played`.
    pub fn of(
        scenario: &Scenario,
        played: Played,
        trial: &Trial,
        steps: Result<(), Failed>,
        also: Vec<(&'static str, Result<(), String>)>,
        started: Instant,
    ) -> Report {
        let mut checks: Vec<_> = match &steps {
            Ok(()) => scenario.checks.iter().map(|check| (check.name, (check.check)(trial))).collect(),
            Err(_) => Vec::new(),
        };
        checks.extend(also);
        if steps.is_ok() {
            checks.push(("the agent took each prompt once", trial.accepted()));
            checks.push(("the log keeps the capability laws", trial.laws()));
        }
        Report {
            scenario: scenario.name,
            played,
            failed_step: steps.err().map(|failed| failed.0),
            checks,
            seconds: started.elapsed().as_secs_f64(),
            cost_usd: if played == Played::Live(Against::RealModel) { trial.cost_usd() } else { None },
        }
    }

    pub fn passed(&self) -> bool {
        self.failed_step.is_none() && self.checks.iter().all(|(_, result)| result.is_ok())
    }

    pub fn assert_passed(&self) {
        assert!(self.passed(), "{self}");
    }

    pub fn assert_failed(&self, name: &str, saying: &str) {
        let failed = self
            .checks
            .iter()
            .any(|(check, result)| *check == name && result.as_ref().is_err_and(|why| why.contains(saying)));
        assert!(failed, "expected {name:?} to fail, saying {saying:?}:\n{self}");
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = if self.passed() { "PASS" } else { "FAIL" };
        write!(f, "{verdict}  {:<22} {:<9} {:>6.1}s", self.scenario, self.played.to_string(), self.seconds)?;
        if let Some(cost) = self.cost_usd {
            write!(f, "  ${cost:.5}")?;
        }
        if let Some(step) = &self.failed_step {
            write!(f, "\n        x {step}")?;
        }
        for (name, result) in &self.checks {
            if let Err(why) = result {
                write!(f, "\n        x {name}: {why}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::Capabilities;
    use protocol::event::EventBody;
    use protocol::model::{RunId, Seq};
    use protocol::prompt::{Prompt, PromptFrom};

    use super::Trial;

    fn trial(taken: usize, claims_modes: bool) -> Trial {
        let run = Some(RunId::new(1));
        let mut log = Vec::new();
        let mut record = |run, body| super::record(&mut log, run, body);
        record(
            run,
            EventBody::AgentStarted {
                login: None,
                pid: 1,
                resumed: false,
                build: None,
                previous_build: None,
                capabilities: None,
            },
        );
        record(
            None,
            EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Go"), from: PromptFrom::Person },
        );
        for _ in 0..taken {
            record(run, EventBody::PromptTaken { prompt: Seq::new(2) });
        }
        record(run, EventBody::AgentMode { mode: protocol::fixtures::plan_mode(), from: None });
        let claims = if claims_modes { crate::codex::description().capabilities } else { Capabilities::default() };
        Trial { log, claims: vec![(RunId::new(1), claims)], ..Trial::default() }
    }

    #[test]
    fn a_log_that_keeps_the_laws_passes_and_one_that_breaks_them_says_how() {
        assert_eq!(trial(1, true).laws(), Ok(()));
        let twice = trial(2, true).laws().unwrap_err();
        assert!(twice.contains("PromptSettlesOnce"), "{twice}");
        let unclaimed = trial(1, false).laws().unwrap_err();
        assert!(unclaimed.contains("OnlyWhatsClaimed"), "{unclaimed}");
    }
}
