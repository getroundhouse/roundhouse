use protocol::capability::calls::output::Ended;
use protocol::capability::calls::{Call, CallOutput};
use protocol::capability::turns::OwnTurn;
use protocol::event::{About, AgentTask, ContentBlock, EventBody, TaskChange};
use protocol::model::{ApprovalId, CommandId, PromptFrom, Seq, SubagentId, TaskId, ToolUseId};

pub enum Evidence<'a> {
    Call(&'a ToolUseId, &'a Call),
    Result {
        id: &'a ToolUseId,
        task: Option<&'a TaskId>,
        denied: bool,
    },
    Dropped(&'a ToolUseId),
    Resolution(&'a ApprovalId),
    Command(&'a CommandId),
    Goal(Seq),
    Repeat(Seq),
    /// What started the turn a request failed in.
    Tried(Seq),
    Answer(Seq, &'a ApprovalId),
    Task(Task<'a>),
    Start(&'a ToolUseId, SubagentId),
    End(&'a SubagentId),
}

pub struct Task<'a> {
    pub id: &'a TaskId,
    pub call: Option<&'a ToolUseId>,
    pub parent: Option<&'a SubagentId>,
    pub child: Option<&'a SubagentId>,
    pub outcome: bool,
}

impl<'a> Task<'a> {
    fn listed(task: &'a AgentTask, outcome: bool) -> Self {
        Self {
            id: &task.id,
            call: task.call.as_ref(),
            parent: task.part_of.as_ref(),
            child: task.subagent.as_ref(),
            outcome,
        }
    }
}

/// The member is the original block or list index, including entries which supply no link.
#[expect(clippy::wildcard_enum_match_arm, reason = "only explicit references and their targets supply links")]
pub fn visit<'a, E>(body: &'a EventBody, mut emit: impl FnMut(usize, Evidence<'a>) -> Result<(), E>) -> Result<(), E> {
    match body {
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => calls(blocks, emit)?,
        EventBody::GoalResolved { blocked, .. } => emit(0, Evidence::Goal(*blocked))?,
        EventBody::RequestFailed { subagent: None, again, tries, .. } => {
            if let Some(again) = again {
                emit(0, Evidence::Repeat(again.previous))?;
            }
            if let Some(tried) = tries.last() {
                emit(1, Evidence::Tried(tried.from))?;
            }
        }
        EventBody::QuestionWithdrawn { asked, question_id, .. }
        | EventBody::UserPrompt { from: PromptFrom::QuestionReply { asked, question_id, .. }, .. } => {
            emit(0, Evidence::Answer(*asked, question_id))?;
        }
        EventBody::ToolCallDropped { tool_use_id } => emit(0, Evidence::Dropped(tool_use_id))?,
        EventBody::ApprovalRequested { about: About::Command(id), .. }
        | EventBody::CommandStarted { id, .. }
        | EventBody::CommandEnded { id, .. } => emit(0, Evidence::Command(id))?,
        EventBody::ApprovalResolved { approval_id, .. } => emit(0, Evidence::Resolution(approval_id))?,
        EventBody::AgentTasks { tasks, .. } => {
            for (member, task) in tasks.iter().enumerate() {
                if task.call.is_some() {
                    emit(member, Evidence::Task(Task::listed(task, false)))?;
                }
            }
        }
        EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) => {
            for (member, ending) in ended.iter().enumerate() {
                emit(member, Evidence::Task(Task::listed(&ending.task, true)))?;
            }
        }
        EventBody::TaskChanged { task, change, call, outcome } => {
            let outcome = *change == TaskChange::Ended && outcome.is_some();
            if call.is_some() || outcome {
                emit(0, Evidence::Task(Task { id: task, call: call.as_ref(), parent: None, child: None, outcome }))?;
            }
        }
        EventBody::SubagentStarted { call, .. } => {
            if let Some(child) = body.subagent_started() {
                emit(0, Evidence::Start(call, child))?;
            }
        }
        EventBody::SubagentEnded { subagent, .. } => emit(0, Evidence::End(subagent))?,
        _ => {}
    }
    Ok(())
}

fn calls<'a, E>(
    blocks: &'a [ContentBlock],
    mut emit: impl FnMut(usize, Evidence<'a>) -> Result<(), E>,
) -> Result<(), E> {
    for (member, block) in blocks.iter().enumerate() {
        match block {
            ContentBlock::Call { id, call } => emit(member, Evidence::Call(id, call))?,
            ContentBlock::CallResult { tool_use_id, output, denied, .. } => {
                let task = background(output);
                emit(member, Evidence::Result { id: tool_use_id, task, denied: denied.is_some() })?;
            }
            ContentBlock::Text { .. }
            | ContentBlock::Thinking { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Unknown => {}
        }
    }
    Ok(())
}

#[expect(clippy::wildcard_enum_match_arm, reason = "only command and backgrounded results carry a task ID")]
fn background(output: &CallOutput) -> Option<&TaskId> {
    match output {
        CallOutput::Command(command) => {
            if let Ended::Backgrounded { task } = &command.ended {
                Some(task)
            } else {
                None
            }
        }
        CallOutput::Backgrounded { task } => task.as_ref(),
        _ => None,
    }
}
