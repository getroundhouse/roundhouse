use crate::capability::Capabilities;
use crate::capability::approvals::{AfterDenial, ApprovalMode, Asks, Decision, Remember, Request};
use crate::capability::asking::{Choose, PlanContext, Question, QuestionOption, TypedAnswer};
use crate::capability::settings::Effort;
use crate::event::{About, EventBody, FailureKind, RequestFailure, SessionEvent, TurnOutcome};
use crate::model::{
    Account, AccountDefault, AccountId, AgentKind, AgentSessionId, ApprovalId, BranchName, ChildStatus, ChildWorktree,
    Draft, GithubAccount, GithubApp, GithubAppId, GithubLoginKind, GithubSignIn, GithubSignInStatus, GithubUserId,
    GithubUserNumber, HeldGithubLogin, Interaction, InteractionMode, MadeBy, ModelName, Place, Rev, Seq, Session,
    SessionStatus, SetupStatus, StartedBy, Subagent, SubagentId, SubagentStatus, TitleSource, Workspace,
    WorkspaceStatus,
};

/// A session in the workspace `w`, idle with nothing in its log. Its agent is Claude, running Opus with full access at
/// extra-high effort, as a chat that names none of them does.
pub fn session(id: &str) -> Session {
    Session {
        speed: crate::capability::settings::Speed::Standard,
        composer: None,
        id: id.into(),
        workspace_id: "w".into(),
        agent: AgentKind::Claude,
        agent_capabilities: None,
        model: ModelName::named("opus"),
        mode: super::full_access(),
        effort: Effort::Xhigh,
        status: SessionStatus::Idle,
        last_seq: Seq::default(),
        created_at_ms: 0,
        started_by: StartedBy::Person,
        updated_at_ms: 0,
        title: None,
        closed_at_ms: None,
        reply_seq: Seq::default(),
        reply_outcome: None,
        turn_started_at_ms: None,
        user_active_at_ms: None,
        read_seq: Seq::default(),
        background_tasks: Vec::new(),
        follows: Vec::new(),
        account: None,
        account_source: None,
        queued: Vec::new(),
        queue_held: false,
        placed_automatically: false,
        needs_an_account: false,
        interaction: Interaction::Typing,
        draft: Draft::default(),
        decision_draft: None,
        open_approvals: Vec::new(),
        untaken: None,
        agent_opened: None,
        rev: Rev::default(),
        title_source: TitleSource::default(),
        retry: None,
    }
}

/// Ready, in the repository `r`, on a branch named for its ID. Its worker runs on this machine and hasn't said where
/// the worktree is.
pub fn workspace(id: &str) -> Workspace {
    Workspace {
        id: id.into(),
        repository_id: None,
        project_id: "r".into(),
        name: id.into(),
        branch: id.into(),
        base_ref: None,
        path: None,
        status: WorkspaceStatus::Ready,
        provider: "local".into(),
        instance_id: id.into(),
        created_at_ms: 0,
        started_by: StartedBy::Person,
        archived_at_ms: None,
        user_active_at_ms: None,
        setup: SetupStatus::Succeeded,
        port_base: 55_000,
        rev: Rev::default(),
        title: None,
        title_source: TitleSource::default(),
        pull_request_link: None,
        comment_draft: None,
        pull_request_branch: None,
    }
}

pub fn child_worktree(id: &str) -> ChildWorktree {
    ChildWorktree {
        id: id.into(),
        workspace_id: "w".into(),
        path: format!("/ws/.children/w/{id}"),
        branch: BranchName::from(format!("w/{id}")),
        session_id: "s".into(),
        made_by: MadeBy::Agent,
        created_at_ms: 0,
        status: ChildStatus::Ready,
        branches: None,
        rev: Rev::default(),
    }
}

pub fn account(id: &str) -> Account {
    Account {
        id: id.into(),
        name: None,
        login_agent: None,
        held_login: None,
        used_at_ms: None,
        reserve: None,
        rev: Rev::default(),
    }
}

pub fn claude_default(account: &AccountId) -> AccountDefault {
    AccountDefault { agent: AgentKind::Claude, account: account.clone(), automatic: false }
}

pub fn github_user(number: u64) -> GithubUserNumber {
    GithubUserNumber { id: GithubUserId::new(number) }
}

pub fn github_account(id: &str) -> GithubAccount {
    GithubAccount {
        id: id.into(),
        user: github_user(1),
        held_login: Some(HeldGithubLogin {
            how: GithubLoginKind::Token,
            connected_at_ms: 0,
            ends_at_ms: None,
            needs_sign_in: false,
        }),
        installation: None,
        rev: Rev::default(),
    }
}

pub fn github_app(id: u64) -> GithubApp {
    GithubApp { id: GithubAppId::new(id), rev: Rev::default() }
}

pub fn github_sign_in(id: &str) -> GithubSignIn {
    let code = "WDJB-MJHT".into();
    let address = "https://github.com/login/device".to_string();
    GithubSignIn {
        id: id.into(),
        status: GithubSignInStatus::Waiting { code, address, code_ends_at_ms: 900_000 },
        rev: Rev::default(),
    }
}

pub fn event(seq: Seq, body: EventBody) -> SessionEvent {
    SessionEvent {
        timing: None,
        answered_by: None,
        session_id: "s".into(),
        seq,
        ts_ms: 0,
        run: None,
        subagent: None,
        place: Place::new(seq.get()),
        interaction: InteractionMode::Typing,
        body,
        raw: None,
    }
}

pub fn conversation_opened(id: AgentSessionId) -> EventBody {
    EventBody::AgentInit {
        launch_only: true,
        recovered: false,
        agent_session_id: Some(id),
        model: None,
        cwd: None,
        mode: None,
        agent_version: None,
    }
}

pub fn turn_init(mode: Option<ApprovalMode>) -> EventBody {
    EventBody::AgentInit {
        launch_only: false,
        recovered: false,
        agent_session_id: None,
        model: None,
        cwd: None,
        mode,
        agent_version: None,
    }
}

/// A test about another of its fields sets that on what this returns, since an event can't take struct update syntax.
pub fn turn_ended(outcome: TurnOutcome) -> EventBody {
    EventBody::TurnEnded {
        outcome,
        result: None,
        errors: Vec::new(),
        duration_ms: None,
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: false,
        reply: None,
    }
}

pub fn started_claiming(claims: Capabilities) -> EventBody {
    let capabilities = Some(Box::new(claims));
    EventBody::AgentStarted { login: None, pid: 1, resumed: false, build: None, previous_build: None, capabilities }
}

pub fn request_failed(message: &str, subagent: Option<&str>) -> EventBody {
    let failure =
        RequestFailure { http_status: None, message: message.into(), kind: FailureKind::Limit, resets_at_ms: None };
    EventBody::RequestFailed { subagent: subagent.map(Into::into), failure, again: None, tries: Vec::new() }
}

pub fn subagent_started(call: &str, in_background: bool) -> EventBody {
    let subagent = Some(SubagentId::of_call(&call.into()));
    EventBody::SubagentStarted {
        call: call.into(),
        subagent,
        kind: None,
        description: None,
        prompt: None,
        in_background,
    }
}

pub fn subagent(call: &str) -> Subagent {
    Subagent {
        session_id: "s".into(),
        id: call.into(),
        call: call.into(),
        kind: None,
        description: None,
        prompt: None,
        in_background: false,
        model: None,
        status: SubagentStatus::Working,
        started_at_ms: 0,
        ended_at_ms: None,
        context_tokens: None,
        calls: 0,
        lately: None,
        report: None,
        rev: Rev::default(),
        report_repeats: Vec::new(),
    }
}

/// An approval request, for a test to set what it's about and turn into [`EventBody::ApprovalRequested`] with `into`.
#[derive(Clone)]
pub struct ApprovalRequest {
    pub approval_id: ApprovalId,
    pub request: Request,
    pub about: About,
    pub asked_by: Option<SubagentId>,
}

pub fn approval_request(id: &str, asks: Asks) -> ApprovalRequest {
    let request = Request { asks, suggested: Vec::new(), always: false, why: None };
    ApprovalRequest { approval_id: id.into(), request, about: About::Itself, asked_by: None }
}

impl ApprovalRequest {
    #[must_use]
    pub fn because(mut self, why: &str) -> Self {
        self.request.why = Some(why.into());
        self
    }
}

impl From<ApprovalRequest> for EventBody {
    fn from(request: ApprovalRequest) -> Self {
        let ApprovalRequest { approval_id, request, about, asked_by } = request;
        EventBody::ApprovalRequested { approval_id, request: Box::new(request), about, asked_by }
    }
}

pub fn question(text: &str, labels: &[&str], several: bool) -> Question {
    let option =
        |label: &&str| QuestionOption { label: (*label).into(), description: None, recommended: false, preview: None };
    Question {
        text: text.into(),
        header: None,
        options: labels.iter().map(option).collect(),
        choose: if several { Choose::Several } else { Choose::One },
        typed: TypedAnswer::Yes,
    }
}

pub fn to_run(command: &str) -> Asks {
    Asks::Call { call: crate::capability::calls::Call::Command(super::typed_command(command)) }
}

pub fn asking(questions: Vec<Question>) -> Asks {
    Asks::Questions { questions }
}

pub fn plan(plan: &str) -> Asks {
    Asks::Plan { plan: plan.into(), file: None }
}

pub fn decided(id: &str, decision: Decision) -> EventBody {
    EventBody::ApprovalResolved { approval_id: id.into(), decision: Some(Box::new(decision)), by_setting: false }
}

pub fn cancelled(id: &str) -> EventBody {
    EventBody::ApprovalResolved { approval_id: id.into(), decision: None, by_setting: false }
}

pub fn allow_once() -> Decision {
    Decision::Allow { remember: Remember::Once }
}

pub fn approve_plan() -> Decision {
    Decision::ApprovePlan { context: PlanContext::Kept }
}

pub fn deny(words: Option<&str>) -> Decision {
    Decision::Deny { words: words.map(str::to_string), then: AfterDenial::Continue, keep: None }
}
