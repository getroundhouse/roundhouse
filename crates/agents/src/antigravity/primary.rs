//! Antigravity looks up `--agent` by name. A separate directory keeps the worker's other files
//! out of the CLI's search path and leaves the person's settings alone.

use std::fs;

use crate::AgentError;

/// Allow only tools that do their own work. Dynamic Workflows can also start subagents.
/// The CLI adds MCP tools itself. See `docs/reference/antigravity-cli.md`.
const TOOLS: [&str; 8] =
    ["edit_file", "manage_task", "read_file", "run_command", "schedule", "search_web", "update_steps", "write_file"];

fn definition(name: &str, chat_questions: bool) -> String {
    let mut tools = TOOLS.to_vec();
    let instructions = if chat_questions {
        "Use Roundhouse for ordinary questions and to delegate work."
    } else {
        tools.push("ask_question");
        "You are working in a Roundhouse chat."
    };
    let tools = serde_json::json!(tools);
    format!(
        "---\nname: {name}\ndescription: Roundhouse chat\nmainAgent: true\nsubagent: false\ntools: {tools}\n---\n{instructions}\n"
    )
}

pub(super) struct Primary {
    directory: tempfile::TempDir,
    name: String,
}

impl Primary {
    pub(super) fn create(chat_questions: bool) -> Result<Self, AgentError> {
        let directory = tempfile::Builder::new().prefix("roundhouse-agent-").tempdir()?;
        let agents = directory.path().join(".agents/agents");
        fs::create_dir_all(&agents)?;
        let name = format!("roundhouse-{}", uuid::Uuid::new_v4().simple());
        fs::write(agents.join(format!("{name}.md")), definition(&name, chat_questions))?;
        Ok(Self { directory, name })
    }

    pub(super) fn args(&self) -> Result<[&str; 4], AgentError> {
        let path = self
            .directory
            .path()
            .to_str()
            .ok_or_else(|| AgentError::Refused("Antigravity needs a UTF-8 path to the agent definition".into()))?;
        Ok(["--add-dir", path, "--agent", &self.name])
    }
}
