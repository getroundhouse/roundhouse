use std::borrow::Cow;

use protocol::capability::output::ThinkingForm;
use protocol::event::ContentBlock;

/// Declaration order places a call's texts around the ones it nests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Prompt,
    Text,
    Thinking,
    /// When it's the agent's words, such as what it said a command is for.
    Title,
    Pill,
    /// The name over the lines a call opens to, such as a file's path.
    Label,
    Command,
    Input,
    Output,
    McpText(u32),
    Original,
    Structured,
    /// All of what went wrong, under a call's line.
    Error,
    /// What the person said as they denied a call.
    Said,
    File,
    Notice,
    /// Its matches are marked but not counted, and never the one shown, since what it sums up is counted, and shown
    /// open.
    Summary,
    Asked,
    /// A subagent's report, when its own words don't say it.
    Report,
    Advice,
    Ask,
    Answer,
    Findings,
    Found,
    Link(u32),
    FoundPath(u32),
    FoundLines(u32),
    GoalBlocked,
    GoalMet,
    TurnError,
    FailedRequest,
    /// What the agent last printed before it stopped unexpectedly.
    Exit,
    Question,
    QuestionContext,
    /// What was answered to the question, after `Question`, since a call's texts go in the order of their parts.
    Answered,
    AnswerNote,
    WithdrawalReason,
}

impl Part {
    pub fn nth(nth: fn(u32) -> Self, index: usize) -> Self {
        nth(u32::try_from(index).unwrap_or(u32::MAX))
    }

    pub fn name(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Part::Prompt | Part::Asked => "prompt",
            Part::Text => "text",
            Part::Thinking => "thinking-text",
            Part::Title => "title",
            Part::Pill => "pill",
            Part::Label => "label",
            Part::Command => "command",
            Part::Input => "input",
            Part::Output | Part::McpText(0) => "output",
            Part::Original => "original",
            Part::McpText(n) => return Cow::Owned(format!("mcp-text-{n}")),
            Part::Structured => "structured",
            Part::Error => "error",
            Part::Said => "said",
            Part::File => "file",
            Part::Notice => "notice",
            Part::Summary | Part::Findings => "summary",
            Part::Report => "report",
            Part::Advice => "advice",
            Part::Ask => "ask",
            Part::Answer => "answer",
            Part::Found => "found",
            Part::Link(n) => return Cow::Owned(format!("link-{n}")),
            Part::FoundPath(n) => return Cow::Owned(format!("found-path-{n}")),
            Part::FoundLines(n) => return Cow::Owned(format!("found-lines-{n}")),
            Part::GoalBlocked => "goal-blocked",
            Part::GoalMet => "goal-met",
            Part::TurnError => "turn-error",
            Part::FailedRequest => "failed-request",
            Part::Exit => "exit",
            Part::Question => "question",
            Part::QuestionContext => "question-context",
            Part::Answered => "answered",
            Part::AnswerNote => "answer-note",
            Part::WithdrawalReason => "withdrawal-reason",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fold {
    Thinking,
    Highlights,
    Output,
    /// The structured data in an MCP result. Closing it leaves the original text in view.
    Structured,
    Tasks,
    Calls,
    Earlier,
}

impl Fold {
    /// Only thinking and a tool's output open.
    pub fn of(block: &ContentBlock) -> Self {
        if let ContentBlock::Thinking { form, .. } = block { Self::thinking(*form) } else { Self::Output }
    }

    pub fn thinking(form: Option<ThinkingForm>) -> Self {
        if form == Some(ThinkingForm::Highlights) { Self::Highlights } else { Self::Thinking }
    }
}
