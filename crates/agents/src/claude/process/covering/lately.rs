use std::collections::VecDeque;

use protocol::event::{AgentRunState, ContentBlock, EventBody};

const KEPT: usize = 16;

#[derive(Default)]
pub(super) struct Lately {
    doings: VecDeque<String>,
    /// True from when it takes a prompt or starts a turn by itself until the turn ends, so what's said meanwhile finds
    /// it busy with something else, rather than thinking about it.
    pub(super) in_turn: bool,
    in_background: usize,
}

impl Lately {
    /// A subagent's own events are left out, since the stand-in speaks for the agent.
    pub(super) fn heard(&mut self, body: &EventBody) {
        match body {
            // The CLI says whenever it's at work, so a turn the agent starts by itself is one too, whatever started it.
            // A turn that starts straight after another ends has a new `init` and no change of state between.
            EventBody::PromptTaken { .. }
            | EventBody::AgentInit { .. }
            | EventBody::AgentState { state: AgentRunState::Running | AgentRunState::RequiresAction } => {
                self.in_turn = true;
            }
            EventBody::AgentState { state: AgentRunState::Idle } => self.in_turn = false,
            EventBody::OwnTurn(_) => {
                self.in_turn = true;
                self.note("started a turn by itself, after something it was waiting on ended".into());
            }
            EventBody::TurnEnded { .. } => {
                self.in_turn = false;
                self.note("finished its turn".into());
            }
            EventBody::AgentTasks { tasks, .. } => self.in_background = tasks.len(),
            EventBody::SubagentStarted { description, in_background, .. } => {
                self.subagent_started(description.as_deref(), *in_background);
            }
            EventBody::SubagentEnded { report, .. } => self.subagent_ended(report.as_deref()),
            EventBody::Assistant { subagent: None, blocks, .. } => self.assistant(blocks),
            EventBody::UserPrompt { .. }
            | EventBody::PromptDropped { .. }
            | EventBody::PromptUnconfirmed { .. }
            | EventBody::AgentStarted { .. }
            | EventBody::AgentState { state: AgentRunState::Unknown }
            | EventBody::TaskChanged { .. }
            | EventBody::AgentLimits { .. }
            | EventBody::SubagentContext { .. }
            | EventBody::Assistant { .. }
            | EventBody::AgentUser { .. }
            | EventBody::ToolCallDropped { .. }
            | EventBody::RequestFailed { .. }
            | EventBody::ApprovalRequested { .. }
            | EventBody::ApprovalResolved { .. }
            | EventBody::AgentExited { .. }
            | EventBody::Notice { .. }
            | EventBody::AgentMode { .. }
            | EventBody::AgentOther { .. }
            | EventBody::AgentCompacting { .. }
            | EventBody::CompactionAsked { .. }
            | EventBody::AgentCompacted { .. }
            | EventBody::QuestionAsked { .. }
            | EventBody::QuestionWithdrawn { .. }
            | EventBody::GoalBlocked { .. }
            | EventBody::GoalResolved { .. }
            | EventBody::GoalMet(_)
            | EventBody::ModelRerouted(_)
            | EventBody::CacheExpired { .. }
            | EventBody::AgentChanged { .. }
            | EventBody::ConversationStarted { .. }
            | EventBody::CommandAsked { .. }
            | EventBody::CommandStarted { .. }
            | EventBody::CommandEnded { .. }
            | EventBody::ChatTitleChecked(_)
            | EventBody::WorkspaceTitleChecked(_)
            | EventBody::Diagnostic { .. }
            | EventBody::Unknown => {}
        }
    }

    fn subagent_started(&mut self, description: Option<&str>, in_background: bool) {
        let place = if in_background { " in the background" } else { "" };
        self.note(format!("started a subagent{place}: {}", clip(description.unwrap_or("a task"), 120)));
    }

    fn subagent_ended(&mut self, report: Option<&str>) {
        let found = report.map_or_else(String::new, |report| format!(": {}", clip(report, 200)));
        self.note(format!("a subagent finished{found}"));
    }

    fn assistant(&mut self, blocks: &[ContentBlock]) {
        for block in blocks {
            match block {
                ContentBlock::Thinking { text } => self.note(format!("thought: {}", clip(text, 200))),
                ContentBlock::Text { text, .. } => self.note(format!("said: {}", clip(text, 160))),
                ContentBlock::Call { call, .. } => self.note(called(call)),
                ContentBlock::CallResult { .. } | ContentBlock::Image { .. } | ContentBlock::Unknown => {}
            }
        }
    }

    pub(super) fn said_to(&mut self, text: &str) {
        self.note(format!("the person said: {}", clip(text, 160)));
    }

    pub(super) fn asking(&self, text: &str) -> String {
        let doing = if self.in_turn {
            "You're in the middle of something else."
        } else {
            "You're thinking about what they just said."
        };
        let in_background = match self.in_background {
            0 => String::new(),
            1 => " You have 1 thing running in the background.".into(),
            n => format!(" You have {n} things running in the background."),
        };
        let doings: Vec<String> = self.doings.iter().map(|doing| format!("- {doing}")).collect();
        format!(
            "The person just said: \"{text}\"\n\n{doing}{in_background} What you've been doing lately, oldest \
             first:\n{}",
            doings.join("\n")
        )
    }

    fn note(&mut self, doing: String) {
        self.doings.push_back(doing);
        while self.doings.len() > KEPT {
            self.doings.pop_front();
        }
    }
}

fn called(call: &protocol::capability::calls::Call) -> String {
    let form = serde_json::to_value(call).unwrap_or_default();
    let kind = form["kind"].as_str().unwrap_or("tool").replace('_', " ");
    let on = ["description", "command", "path", "pattern", "query", "url", "prompt", "name"]
        .iter()
        .find_map(|field| form[field].as_str())
        .map_or_else(String::new, |on| format!(": {}", clip(on, 120)));
    format!("called {kind}{on}")
}

fn clip(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most { line } else { format!("{}…", line.chars().take(most).collect::<String>()) }
}
