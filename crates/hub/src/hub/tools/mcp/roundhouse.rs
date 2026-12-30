//! The two MCP versions list different PR reads and share the same calls.
use serde_json::{Map, Value};

use super::{
    Called, Caller, computers, controls, diff_comments, follows, hub, messages, project, proposals, pull_request,
    pull_requests, questions, reads, workspaces,
};

/// Every tool after `reading`, the tool that reads pull requests, which differs between the versions of MCP.
pub(super) fn listed(reading: Value, can_ask: bool) -> Vec<Value> {
    let mut tools = vec![reading];
    tools.extend(follows::definitions());
    tools.push(diff_comments::definition());
    tools.extend(proposals::definitions());
    if can_ask {
        tools.push(questions::asking());
        tools.push(questions::withdrawing());
    }
    tools.push(questions::answering());
    tools.push(project::definition());
    tools.push(project::changing());
    tools.extend(hub::definitions());
    tools.extend(reads::definitions());
    tools.push(workspaces::definition());
    tools.push(workspaces::chat::definition());
    tools.extend(messages::definitions());
    tools.extend(controls::definitions());
    tools.extend(computers::definitions());
    tools
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    PullRequest,
    PullRequests,
    Follow,
    FollowChat,
    StopFollowing,
    DiffComments,
    Propose,
    Revise,
    Withdraw,
    GetProposal,
    AnswerProposal,
    AskQuestion,
    WithdrawQuestion,
    AnswerQuestion,
    GetProject,
    ConfigureProject,
    UpdateProject,
    GetHub,
    ConfigureHub,
    StartWorkspace,
    StartChat,
    PromptChat,
    ChangeChatQueue,
    ListComputers,
    RunOnComputer,
    ComputerCommand,
    StopComputerCommand,
    Control(&'static controls::Control),
    Read(&'static reads::Read),
}

impl Tool {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            pull_requests::READ => Some(Tool::PullRequests),
            follows::FOLLOW => Some(Tool::Follow),
            follows::CHAT => Some(Tool::FollowChat),
            follows::STOP => Some(Tool::StopFollowing),
            pull_request::NAME => Some(Tool::PullRequest),
            diff_comments::NAME => Some(Tool::DiffComments),
            proposals::PROPOSE => Some(Tool::Propose),
            proposals::REVISE => Some(Tool::Revise),
            proposals::WITHDRAW => Some(Tool::Withdraw),
            proposals::GET => Some(Tool::GetProposal),
            protocol::worker::ASK_QUESTION => Some(Tool::AskQuestion),
            protocol::worker::WITHDRAW_QUESTION => Some(Tool::WithdrawQuestion),
            questions::ANSWER => Some(Tool::AnswerQuestion),
            proposals::ANSWER => Some(Tool::AnswerProposal),
            project::CONFIGURE => Some(Tool::ConfigureProject),
            project::FORMERLY => Some(Tool::UpdateProject),
            hub::GET => Some(Tool::GetHub),
            hub::CONFIGURE => Some(Tool::ConfigureHub),
            project::NAME => Some(Tool::GetProject),
            workspaces::chat::NAME => Some(Tool::StartChat),
            workspaces::START => Some(Tool::StartWorkspace),
            messages::PROMPT => Some(Tool::PromptChat),
            messages::CHANGE => Some(Tool::ChangeChatQueue),
            computers::LIST => Some(Tool::ListComputers),
            computers::RUN => Some(Tool::RunOnComputer),
            computers::WATCH => Some(Tool::ComputerCommand),
            computers::STOP => Some(Tool::StopComputerCommand),
            _ => reads::Read::named(name).map(Tool::Read).or_else(|| controls::Control::named(name).map(Tool::Control)),
        }
    }

    pub(super) async fn call(self, caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
        match self {
            Tool::PullRequests => pull_requests::read(caller, params).await,
            Tool::Follow => follows::follow(caller, params).await,
            Tool::FollowChat => follows::chat(caller, params).await,
            Tool::StopFollowing => follows::stop(caller, params).await,
            Tool::PullRequest => pull_request::call(caller).await,
            Tool::DiffComments => diff_comments::call(caller).await,
            Tool::Propose => proposals::propose(caller, params).await,
            Tool::Revise => proposals::revise(caller, params).await,
            Tool::Withdraw => proposals::withdraw(caller, params).await,
            Tool::GetProposal => proposals::get(caller, params).await,
            Tool::AskQuestion => messages::answer(questions::ask(caller, params).await),
            Tool::WithdrawQuestion => messages::answer(questions::withdraw(caller, params).await),
            Tool::AnswerQuestion => messages::answer(questions::answer(caller, params).await),
            Tool::AnswerProposal => messages::answer(proposals::answer(caller, params).await),
            Tool::Control(control) => control.call(caller, params).await,
            Tool::Read(read) => read.call(caller, params).await,
            Tool::ConfigureProject => project::configure(caller, params).await,
            Tool::UpdateProject => project::renamed(),
            Tool::GetHub => hub::get(caller).await,
            Tool::ConfigureHub => hub::configure(caller, params).await,
            Tool::GetProject => project::call(caller).await,
            Tool::PromptChat => messages::answer(messages::prompt(caller, params).await),
            Tool::ChangeChatQueue => messages::answer(messages::change(caller, params).await),
            Tool::StartChat => workspaces::chat::start(caller, params).await,
            Tool::ListComputers => computers::list(caller, params).await,
            Tool::RunOnComputer => computers::run(caller, params).await,
            Tool::ComputerCommand => computers::watch(caller, params).await,
            Tool::StopComputerCommand => computers::stop(caller, params).await,
            Tool::StartWorkspace => workspaces::start(caller, params).await,
        }
    }
}
