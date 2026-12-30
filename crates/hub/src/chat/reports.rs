use std::sync::Arc;

use protocol::capability::Report;
use protocol::model::RunId;
use tracing::debug;

use crate::hub::{ChatContext, ChatGoal, ChatKey, ChatTodos, ChatToolServers, Hub, Keeper};

impl Hub {
    /// Keeps what a chat's current run says of itself outside the log. One this hub has nowhere to keep yet is dropped,
    /// as one it doesn't know is.
    pub(super) async fn agent_reported(self: &Arc<Self>, chat: &ChatKey, run: RunId, report: Report) {
        let (of, now) = (chat.clone(), self.now_ms());
        match report {
            Report::Context { context } => {
                self.observation_read::<ChatContext>(of, context, now).await;
            }
            Report::Goal { goal } => {
                self.observation_read::<ChatGoal>(of, goal, now).await;
            }
            Report::Todos(todos) => {
                self.observation_read::<ChatTodos>(of, todos, now).await;
            }
            // They go with the run.
            Report::ToolServers { servers } | Report::ToolServerDetails { servers } => {
                let keeper = Keeper::Run(run);
                self.observation_said_by_while::<ChatToolServers>(of, keeper, servers, now, || true).await;
            }
            // The announcer has these, and the transcript has what's live.
            Report::Cache { .. }
            | Report::AccountLimits { .. }
            | Report::Rerouted(_)
            | Report::Covering(_)
            | Report::Covered { .. }
            | Report::Retrying(_)
            | Report::Commands { .. }
            | Report::Skills { .. }
            | Report::Personas { .. }
            | Report::Styles { .. }
            | Report::Models { .. }
            | Report::Speed { .. }
            | Report::Aside { .. }
            | Report::ThinkingProgress { .. }
            | Report::TurnChanges { .. }
            | Report::Retracted(_)
            | Report::Suggestion { .. }
            | Report::CallSummary(_)
            | Report::Notification { .. }
            | Report::CallProgress { .. }
            | Report::Verdict { .. }
            | Report::Denied(_)
            | Report::Rules { .. }
            | Report::Rewound { .. }
            | Report::RewindUndone
            | Report::FilesRestored { .. }
            | Report::WouldRestoreFiles { .. }
            | Report::Findings { .. }
            | Report::Reply { .. }
            | Report::TaskOutput { .. }
            | Report::Pruned { .. }
            | Report::InstructionFiles { .. }
            | Report::Hook(_)
            | Report::Credits(_)
            | Report::Outside { .. }
            | Report::Unknown => {
                // By what it needs, since the report itself can hold what the agent said.
                let (chat_id, needs) = (&chat.chat_id, report.needs());
                debug!(name: "chat.report_kept_nowhere", %chat_id, ?needs, "Dropping a report this hub keeps nowhere");
            }
        }
    }
}
