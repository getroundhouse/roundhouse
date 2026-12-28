use std::collections::HashMap;

use hint_words::{Asked, HintWord, PickedFrom, Proposal, Workspace};
use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::client::reader::{Body, Item};
use protocol::event::ContentBlock;
use transcript::calls::{agent, first_line, typed};

use super::english::{all_common_english, is_boilerplate};
use crate::session_log::SessionLog;

const MAX_HINTS: usize = 160;
const MAX_TEXT_MESSAGES: usize = 24;
const MAX_TOOL_EVENTS: usize = 30;
const MAX_PATH_PARENTS: usize = 2;
/// A proposal's Markdown can be long, so it gives at most this many, leaving room for the names around it.
const MAX_PROPOSAL_MARKDOWN_HINTS: usize = 40;

/// Most immediate first: what's typed, what the field is about, names from the workspace, then words from `chat`, as
/// far as `from` says it was loaded. What's kept of a dictation is `from`, so nothing else goes into them.
pub fn pick(from: &PickedFrom, chat: Option<&SessionLog>) -> Vec<HintWord> {
    let mut collector = HintCollector::default();
    collector.add_prose(&from.typed);
    collector.add_paths(from.attached.iter().chain(&from.open_file));
    if let Some(question) = &from.question {
        collector.add_asked(question);
    }
    if let Some(proposal) = &from.proposal {
        collector.add_proposal(proposal);
    }
    collector.add_paths(&from.comment_on);
    for name in &from.repos {
        collector.add_own_name(name);
    }
    if let Some(workspace) = &from.workspace {
        collector.add_workspace(workspace);
    }
    collector.add_paths(&from.changed);
    if let Some(chat) = chat {
        collector.add_session_log(chat);
    }
    collector.out
}

/// One of each phrase whatever its case, `spelled` unless only the workspace's own names gave it.
pub(super) struct HintCollector {
    seen: HashMap<String, usize>,
    out: Vec<HintWord>,
    /// [`MAX_HINTS`] but while one source is held to a budget.
    limit: usize,
}

impl Default for HintCollector {
    fn default() -> Self {
        Self { seen: HashMap::new(), out: Vec::new(), limit: MAX_HINTS }
    }
}

impl HintCollector {
    /// Already vetted, such as a repository's name.
    fn add_own_name(&mut self, raw: &str) {
        self.insert(raw, true, Whose::Own);
    }

    pub(super) fn add_term(&mut self, raw: &str) {
        self.insert(raw, false, Whose::Named);
    }

    pub(super) fn add_proper_noun(&mut self, raw: &str) {
        self.insert(raw, true, Whose::Named);
    }

    fn add_own_term(&mut self, raw: &str) {
        self.insert(raw, false, Whose::Own);
    }

    fn insert(&mut self, raw: &str, proper_noun: bool, whose: Whose) {
        if self.out.len() >= self.limit {
            return;
        }
        let cleaned = raw.trim().trim_matches(|ch: char| {
            matches!(ch, '`' | '"' | '\'' | ',' | ';' | ':' | '.' | '(' | ')' | '[' | ']' | '{' | '}' | '*')
        });
        if !worth_keeping(cleaned) || (!proper_noun && all_common_english(cleaned)) {
            return;
        }
        let spelled = whose == Whose::Named;
        if let Some(&at) = self.seen.get(&cleaned.to_lowercase()) {
            self.out[at].spelled |= spelled;
        } else {
            self.seen.insert(cleaned.to_lowercase(), self.out.len());
            self.out.push(HintWord { text: cleaned.to_string(), spelled });
        }
    }

    /// The Markdown's spans and identifiers come last, since it's longer and less likely said.
    fn add_proposal(&mut self, proposal: &Proposal) {
        self.add_prose(&proposal.title);
        for question in &proposal.questions {
            self.add_asked(question);
        }
        let limit = std::mem::replace(&mut self.limit, (self.out.len() + MAX_PROPOSAL_MARKDOWN_HINTS).min(MAX_HINTS));
        for markdown in &proposal.markdown {
            self.add_prose(markdown);
        }
        self.limit = limit;
    }

    fn add_asked(&mut self, asked: &Asked) {
        if let Some(header) = &asked.header {
            self.add_short_label(header);
        }
        for option in &asked.options {
            self.add_short_label(&option.label);
            self.add_prose(&option.label);
            if let Some(description) = &option.description {
                self.add_prose(description);
            }
        }
        self.add_prose(&asked.text);
    }

    fn add_paths<'a>(&mut self, paths: impl IntoIterator<Item = &'a String>) {
        for path in paths {
            self.add_path(path);
        }
    }

    pub(super) fn add_path(&mut self, path: &str) {
        let mut segments: Vec<&str> =
            path.split(['/', '\\']).map(str::trim).filter(|seg| !seg.is_empty() && !seg.starts_with('.')).collect();
        if let Some(leaf) = segments.pop() {
            let stem = leaf.rsplit_once('.').map_or(leaf, |(stem, _)| stem);
            if !is_boilerplate(stem) {
                self.add_own_term(stem);
            }
        }
        let mut added_parents = 0;
        for seg in segments.into_iter().rev() {
            if added_parents >= MAX_PATH_PARENTS {
                break;
            }
            if !is_boilerplate(seg) {
                self.add_own_term(seg);
                added_parents += 1;
            }
        }
    }

    fn add_workspace(&mut self, workspace: &Workspace) {
        self.add_own_name(&workspace.name);
        for branch in &workspace.branches {
            self.add_branch(branch);
        }
        if let Some(repo) = &workspace.repo {
            self.add_own_name(repo);
        }
        self.add_paths(&workspace.commented);
        if let Some(title) = &workspace.pull_request {
            self.add_prose(title);
        }
    }

    /// Messages and tool calls have separate budgets, so a turn with dozens of tool calls doesn't crowd out the names
    /// discussed a turn or two earlier.
    fn add_session_log(&mut self, log: &SessionLog) {
        let mut text_messages = 0;
        let mut tool_events = 0;
        for message in log.items().chunk_by(|a, b| a.order.id.seq == b.order.id.seq).rev() {
            if (text_messages >= MAX_TEXT_MESSAGES && tool_events >= MAX_TOOL_EVENTS) || self.out.len() >= MAX_HINTS {
                break;
            }
            self.add_message(message, &mut text_messages, &mut tool_events);
        }
    }

    fn add_short_label(&mut self, label: &str) {
        let label = label.trim();
        if label.split_whitespace().count() <= 3 && !all_common_english(label) {
            self.add_proper_noun(label);
        }
    }

    fn add_branch(&mut self, branch: &str) {
        for seg in branch.split('/') {
            if !is_boilerplate(seg) {
                self.add_own_term(seg);
            }
        }
    }

    fn add_message(&mut self, message: &[std::sync::Arc<Item>], text_messages: &mut usize, tool_events: &mut usize) {
        match &message[0].body {
            Body::Assistant { .. } | Body::AgentUser { .. } => {
                self.add_blocks(message.iter().rev().filter_map(|item| item.block()), text_messages, tool_events);
            }
            Body::UserPrompt { prompt, from, .. } if from.is_person() && *text_messages < MAX_TEXT_MESSAGES => {
                self.add_paths(prompt.files.iter().map(|file| &file.name));
                self.add_prose(&prompt.text);
                *text_messages += 1;
            }
            Body::ApprovalRequested { request, .. } if *tool_events < MAX_TOOL_EVENTS => {
                let Asks::Call { call } = &request.asks else { return };
                self.add_call(call);
                *tool_events += 1;
            }
            Body::SubagentStarted { description, prompt, .. } if *tool_events < MAX_TOOL_EVENTS => {
                description.iter().chain(prompt).for_each(|text| self.add_prose(text));
                *tool_events += 1;
            }
            Body::Notice { message, .. } if *text_messages < MAX_TEXT_MESSAGES => {
                self.add_prose(message);
                *text_messages += 1;
            }
            Body::UserPrompt { .. }
            | Body::ApprovalRequested { .. }
            | Body::SubagentStarted { .. }
            | Body::Notice { .. }
            | Body::PromptTaken { .. }
            | Body::PromptDropped { .. }
            | Body::AgentStarted { .. }
            | Body::AgentInit { .. }
            | Body::AgentState { .. }
            | Body::AgentTasks { .. }
            | Body::OwnTurn(_)
            | Body::SubagentContext { .. }
            | Body::SubagentEnded { .. }
            | Body::ToolCallDropped { .. }
            | Body::Command(_)
            | Body::TurnEnded { .. }
            | Body::RequestFailed { .. }
            | Body::ApprovalResolved { .. }
            | Body::AgentExited { .. }
            | Body::AgentMode { .. }
            | Body::TaskChanged { .. }
            | Body::AgentCompacting { .. }
            | Body::CompactionAsked { .. }
            | Body::AgentCompacted { .. }
            | Body::QuestionAsked { .. }
            | Body::QuestionWithdrawn { .. }
            | Body::GoalBlocked { .. }
            | Body::GoalResolved { .. }
            | Body::GoalMet(_)
            | Body::ModelRerouted(_)
            | Body::CacheExpired { .. }
            | Body::AgentChanged { .. }
            | Body::ConversationStarted { .. }
            | Body::Diagnostic { .. }
            | Body::Unknown => {}
        }
    }

    fn add_blocks<'a>(
        &mut self,
        blocks: impl Iterator<Item = &'a ContentBlock>,
        text_messages: &mut usize,
        tool_events: &mut usize,
    ) {
        let mut had_text = false;
        let mut had_tool = false;
        for block in blocks {
            if let ContentBlock::Call { call, .. } = block {
                if *tool_events < MAX_TOOL_EVENTS {
                    self.add_call(call);
                    had_tool = true;
                }
            } else if let ContentBlock::Text { text, .. } = block
                && *text_messages < MAX_TEXT_MESSAGES
            {
                self.add_prose(text);
                had_text = true;
            }
        }
        *text_messages += usize::from(had_text);
        *tool_events += usize::from(had_tool);
    }

    fn add_call(&mut self, call: &Call) {
        match call {
            Call::Read(file) => self.add_path(&file.path),
            Call::ViewImage(file) => self.add_path(&file.path),
            Call::Write(file) => self.add_path(&file.path),
            Call::Edit(file) => self.add_path(&file.path),
            Call::NotebookEdit(edit) => self.add_path(&edit.path),
            Call::Patch(patch) => {
                for file in &patch.files {
                    self.add_path(&file.path);
                }
            }
            Call::Search(search) => self.add_search(&search.pattern, search.path.as_deref()),
            Call::FindFiles(find) => self.add_search(&find.pattern, find.path.as_deref()),
            Call::Command(command) => self.add_prose(first_line(&command.command)),
            Call::Subagent(start) => {
                if let Some(desc) = agent::description(start) {
                    self.add_prose(desc);
                }
            }
            Call::MessageSubagent(to) => self.add_prose(&to.message),
            Call::Mcp { .. }
            | Call::Other { .. }
            | Call::GenerateImage(_)
            | Call::WriteInput(_)
            | Call::FindInPage(_)
            | Call::Skill(_)
            | Call::Lsp(_)
            | Call::Sleep(_)
            | Call::Monitor(_)
            | Call::Schedule(_)
            | Call::Workflow(_)
            | Call::Todos(_)
            | Call::Questions
            | Call::Plan
            | Call::Unknown => {
                if let Some(summary) = typed::summary(call) {
                    self.add_prose(&summary);
                }
            }
            Call::WaitForSubagents(_) | Call::StopSubagent(_) | Call::Fetch(_) | Call::WebSearch(_) | Call::Advisor => {
            }
        }
    }

    fn add_search(&mut self, pattern: &str, path: Option<&str>) {
        if let Some(path) = path {
            self.add_path(path);
        }
        self.add_prose(pattern);
    }
}

/// Where a name comes from. `Own` is one from the workspace, such as its branch's words or a file name, which a
/// person also says as words. `Named` is any other, such as a package's name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Whose {
    Own,
    Named,
}

fn worth_keeping(cleaned: &str) -> bool {
    if cleaned.len() < 2 || cleaned.len() > 48 || cleaned.starts_with('-') || is_boilerplate(cleaned) {
        return false;
    }
    if cleaned.len() == 2 && !cleaned.chars().all(|ch| ch.is_ascii_uppercase()) {
        return false;
    }
    if !cleaned.chars().any(char::is_alphabetic) {
        return false;
    }
    if !cleaned.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '\'')) {
        return false;
    }
    if cleaned.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let hex_or_dash = cleaned.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let hex_digits = cleaned.chars().filter(char::is_ascii_hexdigit).count();
    !(hex_or_dash && hex_digits >= 8)
}
