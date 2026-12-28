//! Plays a scenario's steps against the adapter, through [`AgentProcess`], as the worker would.

use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use protocol::capability::approvals::{AfterDenial, Asks, Decision, Remember, Request};
use protocol::capability::asking::PlanContext;
use protocol::capability::{Capabilities, Control};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{RunId, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use tokio::sync::mpsc;

use super::scenario::Failed;
use super::trial::Seen;
use crate::{Activity, AgentForeground, AgentOutput, AgentProcess, ExecutionReport, Handoff};

pub const INTERRUPTED: &str = "interrupted";

#[async_trait]
pub trait Launcher: Send {
    async fn launch(
        &mut self,
        run: RunId,
        resume: bool,
        output: mpsc::Sender<AgentOutput>,
    ) -> Result<Arc<dyn AgentProcess>, Failed>;

    /// A stand-in replaying a capture returns once it has reached where `name` was seen.
    async fn made(&mut self, name: &str) -> Result<(), Failed>;

    fn patience(&self) -> std::time::Duration;
}

struct Running {
    agent: Arc<dyn AgentProcess>,
    output: mpsc::Receiver<AgentOutput>,
}

pub struct Driver {
    launcher: Box<dyn Launcher>,
    running: Option<Running>,
    last_run: RunId,
    seen: Vec<Seen>,
    log: Vec<SessionEvent>,
    claims: Vec<(RunId, Capabilities)>,
    marks: Vec<(&'static str, Instant)>,
}

impl Driver {
    pub fn new(launcher: Box<dyn Launcher>) -> Driver {
        Driver {
            launcher,
            running: None,
            last_run: RunId::new(0),
            seen: Vec::new(),
            log: Vec::new(),
            claims: Vec::new(),
            marks: Vec::new(),
        }
    }

    pub async fn start(&mut self) -> Result<(), Failed> {
        self.launch(false).await
    }

    pub async fn resume(&mut self) -> Result<(), Failed> {
        self.launch(true).await
    }

    async fn launch(&mut self, resume: bool) -> Result<(), Failed> {
        if self.running.is_some() {
            return Err(Failed("a step started a process while another ran".into()));
        }
        let (sender, output) = mpsc::channel(1024);
        let run = RunId::new(self.last_run.get() + 1);
        let agent = self.launcher.launch(run, resume, sender).await?;
        let claims = agent.capabilities();
        self.claims.push((run, claims.clone()));
        let capabilities = Some(Box::new(claims));
        let started = EventBody::AgentStarted {
            login: None,
            pid: agent.pid(),
            resumed: resume,
            build: None,
            previous_build: None,
            capabilities,
        };
        self.record(Some(run), started);
        self.last_run = run;
        self.running = Some(Running { agent, output });
        Ok(())
    }

    fn agent(&self) -> Result<Arc<dyn AgentProcess>, Failed> {
        let running = self.running.as_ref().ok_or_else(|| Failed("a step needs a process, and none runs".into()))?;
        Ok(running.agent.clone())
    }

    fn record(&mut self, run: Option<RunId>, body: EventBody) -> Seq {
        super::trial::record(&mut self.log, run, body)
    }

    pub async fn prompt(&mut self, text: &str) -> Result<(), Failed> {
        let seq = self.record(
            None,
            EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text), from: PromptFrom::Person },
        );
        let handoff = Handoff { id: super::trial::prompt_id(seq), prompt: Prompt::new(text), context: None };
        self.agent()?.hand_off(&handoff).await.map_err(|e| Failed(format!("prompting: {e}")))
    }

    pub async fn interrupt(&mut self) -> Result<(), Failed> {
        self.mark(INTERRUPTED);
        self.agent()?.control(&Control::Cancel).await.map_err(|e| Failed(format!("interrupting: {e}")))
    }

    pub fn mark(&mut self, name: &'static str) {
        self.marks.push((name, Instant::now()));
    }

    /// Waits until the agent has made `name`, or, replaying a capture, until the capture reaches where `name` was seen.
    /// It's for what the adapter doesn't say, such as that a command has started.
    pub async fn made(&mut self, name: &str) -> Result<(), Failed> {
        self.launcher.made(name).await
    }

    /// Answers whatever the agent asks meanwhile.
    pub async fn wait(&mut self, what: &str, matches: impl Fn(&AgentOutput) -> bool) -> Result<(), Failed> {
        let deadline = tokio::time::Instant::now() + self.launcher.patience();
        loop {
            let running =
                self.running.as_mut().ok_or_else(|| Failed(format!("waiting for {what} with nothing running")))?;
            let output = match tokio::time::timeout_at(deadline, running.output.recv()).await {
                Ok(Some(output)) => output,
                Ok(None) => return Err(Failed(format!("the agent exited before {what}"))),
                Err(_) => return Err(Failed(format!("timed out waiting for {what}"))),
            };
            let done = matches(&output);
            let asked =
                if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, request, .. }, .. } =
                    &output
                {
                    Some((approval_id.clone(), request.clone()))
                } else {
                    None
                };
            self.keep(output);
            if let Some((approval_id, request)) = asked {
                let agent = self.agent()?;
                let decision = yes(&request);
                // Recorded before it's sent, as the hub records a decision.
                let decided = Box::new(decision.clone());
                let allowed = EventBody::ApprovalResolved {
                    approval_id: approval_id.clone(),
                    decision: Some(decided),
                    by_setting: false,
                };
                self.record(None, allowed);
                let control = Control::Decide { approval: approval_id, decision };
                agent.control(&control).await.map_err(|e| Failed(format!("allowing: {e}")))?;
            }
            if done {
                return Ok(());
            }
        }
    }

    pub async fn turn_ended(&mut self) -> Result<(), Failed> {
        self.wait("the turn to end", |output| {
            matches!(output, AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. })
        })
        .await?;
        self.wait("the agent to be free", |output| {
            matches!(
                output,
                AgentOutput::Execution(ExecutionReport::Foreground(AgentForeground {
                    activity: Activity::Idle,
                    takes_input: true,
                    ..
                }))
            )
        })
        .await
    }

    pub async fn stop(&mut self) -> Result<(), Failed> {
        let Some(mut running) = self.running.take() else { return Ok(()) };
        running.agent.stop().await;
        if running.agent.pid() != 0 {
            return Err(Failed("the agent kept its CLI's pid once the CLI was reaped".into()));
        }
        let deadline = tokio::time::Instant::now() + self.launcher.patience();
        loop {
            match tokio::time::timeout_at(deadline, running.output.recv()).await {
                Ok(Some(output)) => self.keep(output),
                Ok(None) => return Ok(()),
                Err(_) => return Err(Failed("the agent's output didn't end once it was stopped".into())),
            }
        }
    }

    fn keep(&mut self, output: AgentOutput) {
        let run = self.last_run;
        if let Some(body) = output.recorded() {
            self.record(Some(run), body);
        }
        self.seen.push(Seen { run, at: Instant::now(), output });
    }

    pub(crate) async fn finish(mut self) -> (super::trial::Trial, Result<(), Failed>) {
        let stopped = self.stop().await;
        (super::trial::Trial { seen: self.seen, log: self.log, claims: self.claims, marks: self.marks }, stopped)
    }
}

/// Questions are refused, since a scenario has no answers to give.
fn yes(request: &Request) -> Decision {
    match &request.asks {
        Asks::Call { .. } | Asks::Network { .. } => Decision::Allow { remember: Remember::Once },
        Asks::Plan { .. } => Decision::ApprovePlan { context: PlanContext::Kept },
        Asks::Questions { .. } | Asks::Access { .. } | Asks::Server(_) | Asks::Computer { .. } | Asks::Unknown => {
            Decision::Deny { words: None, then: AfterDenial::Continue, keep: None }
        }
    }
}
