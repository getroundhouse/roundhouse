use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::capability::approvals::{AfterDenial, Decision};
use protocol::capability::settings::{Effort, Settings};
use protocol::client::{
    ClientRequest, agent, attachments, conversation, drafts, log, new_workspace, queue, sessions, waits,
};
use protocol::find::transcript::TranscriptMode;
use protocol::model::{
    AgentKind, AnswerSoFar, DecisionDraft, DraftToKeep, ModelName, NewWorkspaceDraftToKeep, Place, RunId, Seq, SoFar,
    UseChoice,
};
use protocol::prompt::Prompt;
use protocol::{fixtures, frame};

use super::asked;

#[test]
fn a_switch_names_the_agent_and_reply_the_person_saw() {
    let request = sessions::SessionSwitchAgent {
        id: "s".into(),
        from: AgentKind::Claude,
        to: AgentKind::Codex,
        reply_seq: Seq::new(9),
    };
    asked(
        ClientRequest::SessionSwitchAgent(request),
        r#"{"method":"session_switch_agent","id":"s","from":"claude","to":"codex","reply_seq":9}"#,
    );
}

#[test]
fn every_request_about_a_session_keeps_its_form() {
    let settings =
        Settings { model: Some(ModelName::named("opus")), mode: Some(fixtures::plan_mode()), ..Settings::default() };
    let create = ClientRequest::SessionCreate(sessions::SessionCreate {
        workspace_id: "w".into(),
        agent: AgentKind::Claude,
        settings,
        client_request_id: Some("q".into()),
    });
    asked(
        create,
        r#"{"method":"session_create","workspace_id":"w","agent":"claude","settings":{"model":"opus","mode":{"unasked":"reads","beyond":"asks","plan":true},"effort":null,"speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null},"client_request_id":"q"}"#,
    );
    asked(
        ClientRequest::SessionEnsure(sessions::SessionEnsure { workspace_id: "w".into(), agent: AgentKind::Claude }),
        r#"{"method":"session_ensure","workspace_id":"w","agent":"claude"}"#,
    );
    asked(
        ClientRequest::SessionList(sessions::SessionList { workspace_id: "w".into() }),
        r#"{"method":"session_list","workspace_id":"w"}"#,
    );
    asked(ClientRequest::SessionGet(sessions::SessionGet { id: "s".into() }), r#"{"method":"session_get","id":"s"}"#);
    let settings = Settings { effort: Some(Effort::High), ..Settings::default() };
    asked(
        ClientRequest::SessionConfigure(sessions::SessionConfigure { id: "s".into(), settings }),
        r#"{"method":"session_configure","id":"s","settings":{"model":null,"mode":null,"effort":"high","speed":null,"thinking":null,"persona":null,"style":null,"verbosity":null,"advisor":null,"budget":null}}"#,
    );
    asked(
        ClientRequest::SessionClose(sessions::SessionClose { id: "s".into() }),
        r#"{"method":"session_close","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionReopen(sessions::SessionReopen { id: "s".into() }),
        r#"{"method":"session_reopen","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionMarkRead(sessions::SessionMarkRead { id: "s".into(), through_seq: Seq::new(9) }),
        r#"{"method":"session_mark_read","id":"s","through_seq":9}"#,
    );
    asked(
        ClientRequest::SessionMarkUnread(sessions::SessionMarkUnread { id: "s".into() }),
        r#"{"method":"session_mark_unread","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionConversationStart(conversation::SessionConversationStart { id: "s".into() }),
        r#"{"method":"session_conversation_start","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionConversationEnd(conversation::SessionConversationEnd { id: "s".into() }),
        r#"{"method":"session_conversation_end","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionRename(sessions::SessionRename { id: "s".into(), title: "Login".into() }),
        r#"{"method":"session_rename","id":"s","title":"Login"}"#,
    );
    let call_off = waits::SessionCallOffWait { id: "s".into(), wait: "w1".into() };
    asked(ClientRequest::SessionCallOffWait(call_off), r#"{"method":"session_call_off_wait","id":"s","wait":"w1"}"#);
}

#[test]
fn moving_a_chat_to_an_account_and_restarting_its_agent_keep_their_form() {
    let moving = sessions::SessionAssignAccount { id: "s".into(), account: "claude-1".into(), force: true };
    let restarting = sessions::SessionRestartAgent { id: "s".into(), run: RunId::new(4), force: true };

    asked(
        ClientRequest::SessionAssignAccount(moving),
        r#"{"method":"session_assign_account","id":"s","account":"claude-1","force":true}"#,
    );
    asked(
        ClientRequest::SessionRestartAgent(restarting),
        r#"{"method":"session_restart_agent","id":"s","run":4,"force":true}"#,
    );
}

/// A move or a restart that leaves `force` out isn't forced, so a client that never stops an agent at work can leave
/// it out.
#[test]
fn stopping_an_agent_unforced_unless_told_and_refused_without_saying_where_or_which_run() {
    let line = br#"{"id":7,"request":{"method":"session_assign_account","id":"s","account":"claude-1"}}"#;
    let nowhere = br#"{"id":7,"request":{"method":"session_assign_account","id":"s"}}"#;
    let restart = br#"{"id":7,"request":{"method":"session_restart_agent","id":"s","run":4}}"#;
    let no_run = br#"{"id":7,"request":{"method":"session_restart_agent","id":"s"}}"#;

    let moving: protocol::client::ClientFrame = frame::decode(line).unwrap();
    let restarting: protocol::client::ClientFrame = frame::decode(restart).unwrap();

    let ClientRequest::SessionAssignAccount(moved) = moving.request else { panic!("{:?}", moving.request) };
    assert!(!moved.force);
    assert!(frame::decode::<protocol::client::ClientFrame>(nowhere).is_err());
    let ClientRequest::SessionRestartAgent(restarted) = restarting.request else { panic!("{:?}", restarting.request) };
    assert!(!restarted.force);
    assert!(frame::decode::<protocol::client::ClientFrame>(no_run).is_err());
}

#[test]
fn every_request_that_reads_a_sessions_log_keeps_its_form() {
    let read = ClientRequest::SessionRead(log::SessionRead {
        id: "s".into(),
        from_seq: Seq::new(1),
        limit: 500,
        max_bytes: None,
        include_raw: false,
    });
    asked(read, r#"{"method":"session_read","id":"s","from_seq":1,"limit":500,"max_bytes":null,"include_raw":false}"#);
    let by_place = ClientRequest::SessionReadPlaces(log::SessionReadPlaces {
        id: "s".into(),
        subagent: Some("toolu_1".into()),
        from_place: Place::new(2),
        limit: 500,
        max_bytes: Some(4096),
        include_raw: true,
    });
    asked(
        by_place,
        r#"{"method":"session_read_places","id":"s","subagent":"toolu_1","from_place":2,"limit":500,"max_bytes":4096,"include_raw":true}"#,
    );
    asked(
        ClientRequest::SessionPromptList(log::SessionPromptList { id: "s".into() }),
        r#"{"method":"session_prompt_list","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionCompactionList(log::SessionCompactionList { id: "s".into() }),
        r#"{"method":"session_compaction_list","id":"s"}"#,
    );
    asked(
        ClientRequest::TranscriptSearch(log::TranscriptSearch {
            query: "login".into(),
            scope: Some(log::TranscriptScope {
                project_id: Some("p".into()),
                archive: protocol::model::ArchiveFilter::Hide,
            }),
        }),
        r#"{"method":"transcript_search","query":"login","scope":{"project_id":"p","archive":"hide"}}"#,
    );
    asked(
        ClientRequest::TranscriptPreview(log::TranscriptPreview {
            query: "login".into(),
            mode: TranscriptMode::AllowTypos,
            workspace: "w".into(),
            newest_ms: 9,
            offset: 0,
        }),
        r#"{"method":"transcript_preview","query":"login","mode":"allow_typos","workspace":"w","newest_ms":9,"offset":0}"#,
    );
    asked(
        ClientRequest::SessionFind(log::SessionFind { id: "s".into(), subagent: None, query: "login".into() }),
        r#"{"method":"session_find","id":"s","subagent":null,"query":"login"}"#,
    );
}

#[test]
fn a_read_of_a_sessions_log_without_include_raw_includes_none() {
    let read = |form: &str| frame::decode::<ClientRequest>(form.as_bytes()).unwrap();

    let by_seq = read(r#"{"method":"session_read","id":"s","from_seq":1,"limit":500,"max_bytes":null}"#);
    let by_place = read(
        r#"{"method":"session_read_places","id":"s","subagent":null,"from_place":1,"limit":500,"max_bytes":null}"#,
    );

    assert!(matches!(by_seq, ClientRequest::SessionRead(log::SessionRead { include_raw: false, .. })), "{by_seq:?}");
    let ClientRequest::SessionReadPlaces(log::SessionReadPlaces { include_raw, .. }) = by_place else {
        panic!("{by_place:?}")
    };
    assert!(!include_raw);
}

#[test]
fn every_request_for_a_sessions_agent_keeps_its_form() {
    let prompt = ClientRequest::SessionPrompt(agent::SessionPrompt {
        id: "s".into(),
        client_msg_id: Some("m".into()),
        prompt: Prompt::new("go"),
    });
    asked(prompt, r#"{"method":"session_prompt","id":"s","client_msg_id":"m","text":"go"}"#);
    let decision = Decision::Deny { words: None, then: AfterDenial::Stop, keep: None };
    asked(
        ClientRequest::SessionDecide(agent::SessionDecide { id: "s".into(), approval_id: "a".into(), decision }),
        r#"{"method":"session_decide","id":"s","approval_id":"a","decision":{"decision":"deny","then":"stop"}}"#,
    );
    asked(
        ClientRequest::SessionCancel(agent::SessionCancel { id: "s".into() }),
        r#"{"method":"session_cancel","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionCompact(agent::SessionCompact { id: "s".into(), client_msg_id: None, keeping: None }),
        r#"{"method":"session_compact","id":"s"}"#,
    );
    asked(
        ClientRequest::SessionCompact(agent::SessionCompact {
            id: "s".into(),
            client_msg_id: None,
            keeping: Some("The API".into()),
        }),
        r#"{"method":"session_compact","id":"s","keeping":"The API"}"#,
    );
    asked(
        ClientRequest::SessionGoal(agent::SessionGoal {
            id: "s".into(),
            change: agent::GoalChange::Start { objective: "Fix the build".into(), budget_tokens: Some(2000) },
        }),
        r#"{"method":"session_goal","id":"s","change":{"action":"start","objective":"Fix the build","budget_tokens":2000}}"#,
    );
    asked(
        ClientRequest::SessionReloadToolServer(agent::SessionReloadToolServer {
            id: "s".into(),
            server: "Linear_Northwind".into(),
        }),
        r#"{"method":"session_reload_tool_server","id":"s","server":"Linear_Northwind"}"#,
    );
    let queue = queue::SessionQueue { id: "s".into(), client_msg_id: "m".into(), prompt: Prompt::new("next") };
    asked(
        ClientRequest::SessionQueue(queue),
        r#"{"method":"session_queue","id":"s","client_msg_id":"m","text":"next"}"#,
    );
    let change = queue::SessionChangeQueued { id: "s".into(), client_msg_id: "m".into(), text: "then".into() };
    asked(
        ClientRequest::SessionChangeQueued(change),
        r#"{"method":"session_change_queued","id":"s","client_msg_id":"m","text":"then"}"#,
    );
    asked(
        ClientRequest::SessionUnqueue(queue::SessionUnqueue { id: "s".into(), client_msg_id: "m".into() }),
        r#"{"method":"session_unqueue","id":"s","client_msg_id":"m"}"#,
    );
    asked(
        ClientRequest::SessionSendQueued(queue::SessionSendQueued { id: "s".into(), client_msg_id: "m".into() }),
        r#"{"method":"session_send_queued","id":"s","client_msg_id":"m"}"#,
    );
}

#[test]
fn every_request_about_files_and_drafts_keeps_its_form() {
    let data = || AttachmentBytes::new(b"ok".to_vec());
    let add = ClientRequest::AttachmentAdd(attachments::AttachmentAdd {
        session_id: "s".into(),
        id: "a1".into(),
        name: "build.log".into(),
        media_type: MediaType::Text,
        data: data(),
    });
    asked(
        add,
        r#"{"method":"attachment_add","session_id":"s","id":"a1","name":"build.log","media_type":"text/plain","data":"b2s="}"#,
    );
    asked(
        ClientRequest::AttachmentRead(attachments::AttachmentRead { session_id: "s".into(), id: "a1".into() }),
        r#"{"method":"attachment_read","session_id":"s","id":"a1"}"#,
    );
    let range = attachments::AttachmentReadRange { session_id: "s".into(), id: "a1".into(), start: 4096, length: 1024 };
    asked(
        ClientRequest::AttachmentReadRange(range),
        r#"{"method":"attachment_read_range","session_id":"s","id":"a1","start":4096,"length":1024}"#,
    );
    asked(
        ClientRequest::AttachmentLocate(attachments::AttachmentLocate { session_id: "s".into(), id: "a1".into() }),
        r#"{"method":"attachment_locate","session_id":"s","id":"a1"}"#,
    );
    asked(
        ClientRequest::AttachmentRemove(attachments::AttachmentRemove { session_id: "s".into(), id: "a1".into() }),
        r#"{"method":"attachment_remove","session_id":"s","id":"a1"}"#,
    );
    let typed = |typed_at_ms| drafts::SessionDraft { id: "s".into(), draft: DraftToKeep::new("half"), typed_at_ms };
    asked(ClientRequest::SessionDraft(typed(None)), r#"{"method":"session_draft","id":"s","draft":{"text":"half"}}"#);
    asked(
        ClientRequest::SessionDraft(typed(Some(1_795_300_000_000))),
        r#"{"method":"session_draft","id":"s","draft":{"text":"half"},"typed_at_ms":1795300000000}"#,
    );
    let answers = SoFar::Answers { answers: vec![AnswerSoFar { picked: vec![1], ..Default::default() }] };
    let draft = |so_far| drafts::SessionDecisionDraft {
        id: "s".into(),
        draft: Some(DecisionDraft { approval_id: "a".into(), so_far }),
    };
    asked(
        ClientRequest::SessionDecisionDraft(draft(answers)),
        r#"{"method":"session_decision_draft","id":"s","draft":{"approval_id":"a","so_far":{"drafts":"answers","answers":[{"picked":[1]}]}}}"#,
    );
    let denying = SoFar::Use { chosen: Some(UseChoice::Deny), words: "Not that".into(), writing: true };
    asked(
        ClientRequest::SessionDecisionDraft(draft(denying)),
        r#"{"method":"session_decision_draft","id":"s","draft":{"approval_id":"a","so_far":{"drafts":"use","chosen":"deny","words":"Not that","writing":true}}}"#,
    );
    asked(
        ClientRequest::SessionDecisionDraft(drafts::SessionDecisionDraft { id: "s".into(), draft: None }),
        r#"{"method":"session_decision_draft","id":"s","draft":null}"#,
    );
}

#[test]
fn every_request_about_the_new_workspace_dialog_keeps_its_form() {
    let dialog = || NewWorkspaceDraftToKeep {
        text: "fix the login".into(),
        files: vec!["f1".into()],
        provider: Some("local".into()),
        ..Default::default()
    };
    asked(
        ClientRequest::NewWorkspaceDraftKeep(drafts::NewWorkspaceDraftKeep { draft: dialog() }),
        r#"{"method":"new_workspace_draft_keep","draft":{"text":"fix the login","files":["f1"],"provider":"local"}}"#,
    );
    let file = drafts::NewWorkspaceDraftFileAdd {
        id: "f1".into(),
        name: "notes.txt".into(),
        media_type: MediaType::Text,
        data: AttachmentBytes::new(b"ok".to_vec()),
    };
    asked(
        ClientRequest::NewWorkspaceDraftFileAdd(file),
        r#"{"method":"new_workspace_draft_file_add","id":"f1","name":"notes.txt","media_type":"text/plain","data":"b2s="}"#,
    );
    asked(
        ClientRequest::NewWorkspaceDraftFileRead(drafts::NewWorkspaceDraftFileRead { id: "f1".into() }),
        r#"{"method":"new_workspace_draft_file_read","id":"f1"}"#,
    );
    asked(
        ClientRequest::NewWorkspaceDraftFileRemove(drafts::NewWorkspaceDraftFileRemove { id: "f1".into() }),
        r#"{"method":"new_workspace_draft_file_remove","id":"f1"}"#,
    );
    let create = new_workspace::NewWorkspaceCreate { made_of: dialog(), client_request_id: "make it".into() };
    asked(
        ClientRequest::NewWorkspaceCreate(create),
        r#"{"method":"new_workspace_create","made_of":{"text":"fix the login","files":["f1"],"provider":"local"},"client_request_id":"make it"}"#,
    );
}

#[test]
fn transcript_search_returns_counts_and_only_the_selected_exchange() {
    use protocol::client::ClientResponse;

    use super::answered;
    let group = log::TranscriptGroup { workspace: "w".into(), count: 33, newest_ms: 9 };
    answered(
        ClientResponse::TranscriptGroups(log::TranscriptGroups {
            mode: TranscriptMode::AllowTypos,
            groups: vec![group],
        }),
        r#"{"result":"transcript_groups","mode":"allow_typos","groups":[{"workspace":"w","count":33,"newest_ms":9}]}"#,
    );
    let exchange = log::Exchange {
        chat: "s".into(),
        seq: Seq::new(7),
        place: Place::new(4),
        at_ms: 9,
        prompt: Some("login".into()),
        from_agent: false,
        reply: None,
        matched_reply: false,
    };
    answered(
        ClientResponse::Preview(log::Preview { exchange: Some(exchange) }),
        r#"{"result":"preview","exchange":{"chat":"s","seq":7,"place":4,"at_ms":9,"prompt":"login","from_agent":false,"reply":null,"matched_reply":false}}"#,
    );
}

#[test]
fn a_question_draft_and_its_answer_name_the_group_in_the_chat() {
    let answer = drafts::ChatQuestionAnswers {
        id: "s".into(),
        question_id: "q".into(),
        answers: vec![protocol::capability::asking::QuestionAnswer::default()],
    };
    asked(
        ClientRequest::ChatQuestionDraft(drafts::ChatQuestionDraft { change: answer.clone(), typed_at_ms: 42 }),
        r#"{"method":"chat_question_draft","id":"s","question_id":"q","answers":[{}],"typed_at_ms":42}"#,
    );
    asked(
        ClientRequest::ChatQuestionAnswer(answer),
        r#"{"method":"chat_question_answer","id":"s","question_id":"q","answers":[{}]}"#,
    );
}
