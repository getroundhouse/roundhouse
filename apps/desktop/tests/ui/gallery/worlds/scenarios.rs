#![cfg(test)]

use protocol::attachment::{Attachment, MediaType};
use protocol::model::{
    AttachmentId, CommentId, CommitId, ContextPart, ContextPartKind, ContextUsage, DiffComment, DiffSide, FileContents,
    GitDiff, LimitWindow, MaxSetBy, ModelLabel, PullRequestNumber, Rev, SessionStatus, SetupStatus, Title, UsageLimit,
    WorkspaceId, WorkspaceStatus,
};
use spec_screens::chats;
use test_hub::{HOUR_MS, HubBuild, NOW_MS, TestHub};

use super::super::screens::FOCUS;
use super::super::{file_chats, patch, pictures, pull_requests, typed_chats, worktree};
use super::accounts;

pub(in super::super) fn finishing_update() -> TestHub {
    older_hub(true)
}

pub(in super::super) fn own_hub() -> TestHub {
    older_hub(false)
}

pub(in super::super) fn hub_update_found() -> TestHub {
    let hub = older_hub(false);
    hub.observe(protocol::fixtures::observed::release_offered(Some(test_hub::BUILD)));
    hub.set_hub_update(protocol::model::HubUpdate {
        looked_at_ms: NOW_MS - HOUR_MS / 2,
        problem: None,
        attempt: None,
        rev: Rev::default(),
    });
    hub
}

fn older_hub(on_demand: bool) -> TestHub {
    let hub = TestHub::builder().build_info(HubBuild::older("0.9.0", 1, on_demand)).build();
    conversation_on(&hub);
    hub
}

/// Returns the screen's own workspace, which comes after the first repository's others.
pub(in super::super) fn sidebar(hub: &TestHub) -> WorkspaceId {
    let roundhouse = hub.project("roundhouse");
    let signal_box = hub.project("signal-box");
    for (name, status) in
        [("alder", SessionStatus::Idle), ("birch", SessionStatus::Running), ("cedar", SessionStatus::WaitingApproval)]
    {
        let id = hub.workspace(&roundhouse, name);
        hub.chat(&id, status, Vec::new());
    }
    let focus = hub.workspace(&roundhouse, FOCUS);
    for (name, status) in [("elm", SessionStatus::Interrupted), ("fir", SessionStatus::Idle)] {
        let id = hub.workspace(&signal_box, name);
        hub.chat(&id, status, Vec::new());
    }
    let archived = hub.workspace(&signal_box, "hazel");
    hub.update_workspace(&archived, |ws| ws.status = WorkspaceStatus::Archived);
    worktree::put_in(hub);
    focus
}

pub(super) fn conversation_on(hub: &TestHub) {
    let focus = sidebar(hub);
    converse(hub, &focus);
}

pub(in super::super) fn with_all_agents() -> TestHub {
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    conversation_on(&hub);
    hub
}

pub(in super::super) fn conversation() -> TestHub {
    let hub = TestHub::new();
    conversation_on(&hub);
    hub
}

/// A hub installed as a service, whose General page has the switch for whether it updates itself.
pub(in super::super) fn updates_itself() -> TestHub {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    conversation_on(&hub);
    hub
}

pub(in super::super) fn archiving() -> TestHub {
    let hub = conversation();
    hub.update_workspace(&WorkspaceId::from("ws-1"), |ws| ws.status = WorkspaceStatus::Archiving);
    hub
}

pub(in super::super) fn context() -> TestHub {
    context_on(accounts::found(), how_full())
}

pub(super) fn context_in(hub: &TestHub) {
    context_with(hub, accounts::found(), how_full());
}

pub(super) fn context_base() -> TestHub {
    let hub = conversation();
    let chat = hub.last_session_id().unwrap();
    hub.say_context(&chat, how_full());
    hub
}

fn context_on(account: accounts::Heard, context: ContextUsage) -> TestHub {
    let hub = TestHub::new();
    context_with(&hub, account, context);
    hub
}

fn context_with(hub: &TestHub, account: accounts::Heard, context: ContextUsage) {
    conversation_on(hub);
    let chat = hub.last_session_id().unwrap();
    hub.update_session(&chat, |session| session.account = Some(account.account.id.clone()));
    hub.say_context(&chat, context);
    accounts::hold(hub, vec![account]);
}

pub(super) fn how_full() -> ContextUsage {
    let part = |name: &str, tokens, kind| ContextPart { name: name.to_string(), tokens, kind };
    ContextUsage {
        used_tokens: 313_500,
        max_tokens: 500_000,
        model_tokens: None,
        max_set_by: None,
        parts: vec![
            part("System prompt", 4_000, ContextPartKind::Used),
            part("System tools", 4_500, ContextPartKind::Used),
            part("System tools (deferred)", 19_500, ContextPartKind::Deferred),
            part("MCP tools", 500, ContextPartKind::Used),
            part("MCP tools (deferred)", 11_500, ContextPartKind::Deferred),
            part("Skills", 6_000, ContextPartKind::Used),
            part("Messages", 298_500, ContextPartKind::Used),
            part("Autocompact buffer", 33_000, ContextPartKind::Buffer),
            part("Free space", 153_500, ContextPartKind::Free),
        ],
    }
}

pub(in super::super) fn context_with_a_models_limit() -> TestHub {
    let fables = UsageLimit {
        window: LimitWindow::ModelSevenDays,
        model: Some(ModelLabel::new("Fable")),
        used_percent: 88,
        resets_at_ms: Some(NOW_MS + 100 * HOUR_MS),
        heard_at_ms: None,
    };
    let mut found = accounts::found();
    found.limits.get_or_insert_default().push(fables);
    context_on(found, how_full())
}

pub(in super::super) fn context_capped() -> TestHub {
    let mut context = how_full();
    (context.used_tokens, context.model_tokens, context.max_set_by) =
        (465_200, Some(1_000_000), Some(MaxSetBy::Settings));
    for part in &mut context.parts {
        part.tokens = match part.name.as_str() {
            "Messages" => 450_200,
            "Free space" => 1_800,
            _ => part.tokens,
        };
    }
    context_on(accounts::found(), context)
}

pub(in super::super) fn context_without_limits() -> TestHub {
    context_on(accounts::Heard { limits: None, ..accounts::found() }, how_full())
}

/// It took a little longer as the hub saw it than the agent counted, and the hub's count is the one shown.
pub(in super::super) fn finished_chat(hub: &TestHub, workspace: &WorkspaceId) {
    let chat = hub.chat(workspace, SessionStatus::Idle, chats::finished());
    hub.last_turn_took(&chat, 108_000);
}

pub(in super::super) fn planning() -> TestHub {
    in_plan_mode(conversation())
}

pub(in super::super) fn in_plan_mode(hub: TestHub) -> TestHub {
    let focus = hub.find_workspace(FOCUS).unwrap();
    let chat = hub.sessions(&focus)[0].id.clone();
    hub.update_session(&chat, |session| session.mode = protocol::fixtures::plan_mode());
    hub
}

pub(in super::super) fn converse(hub: &TestHub, focus: &WorkspaceId) {
    hub.update_workspace(focus, |ws| ws.branch = "sidebar-pr-state".into());
    finished_chat(hub, focus);
    let mut open = pull_requests::checked(pull_requests::open(), 5, 0, 0);
    open.pull_request.number = PullRequestNumber::try_from(182).unwrap();
    let about = &mut open.pull_request.summary.said.about;
    about.url = "https://example.com/pull/182".to_string();
    about.title = "Show PR state in the sidebar".to_string();
    hub.set_pull_request(focus, Some(&open));
}

/// The chat showing is read, as it is on screen.
pub(in super::super) fn unread() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let alder = hub.find_workspace("alder").unwrap();
    let reply = chats::answered(
        "Why does the hub log a warning on every reconnect?",
        "It logs one each time a client goes without saying goodbye. That's ordinary, so it should be a debug line.",
    );
    let elsewhere = hub.chat(&alder, SessionStatus::Idle, reply);
    hub.unread(&elsewhere);
    // Older than the conversation, so the app opens the workspace on that instead, as it opens the chat last worked in.
    let reply = chats::answered(
        "Which colours does GitHub use for a PR's state?",
        "Green for open, purple for merged, red for closed, and grey for a draft.",
    );
    let other_chat = hub.chat(&focus, SessionStatus::Idle, reply);
    hub.unread(&other_chat);
    converse(&hub, &focus);
    hub
}

pub(in super::super) fn chat_tabs() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    for (prompt, reply) in [
        (
            "Which colours does GitHub use for a PR's state?",
            "Green for open, purple for merged, red for closed, and grey for a draft.",
        ),
        (
            "Why does the hub log a warning on every reconnect?",
            "It logs one each time a client goes without saying goodbye.",
        ),
    ] {
        hub.chat(&focus, SessionStatus::Idle, chats::answered(prompt, reply));
    }
    converse(&hub, &focus);
    hub
}

pub(in super::super) fn closed_chats() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    for (prompt, reply, minutes_before_now) in [
        (
            "Why does the hub log a warning on every reconnect?",
            "It logs one each time a client goes without saying goodbye.",
            5 * 60,
        ),
        (
            "Which colours does GitHub use for a PR's state?",
            "Green for open, purple for merged, red for closed, and grey for a draft.",
            9,
        ),
    ] {
        let chat = hub.chat(&focus, SessionStatus::Idle, chats::answered(prompt, reply));
        hub.close(&chat, minutes_before_now);
    }
    converse(&hub, &focus);
    hub
}

pub(in super::super) fn titled() -> TestHub {
    with_titles(conversation())
}

/// The unread hub with each workspace titled, so a row's menu offers a new title.
pub(in super::super) fn unread_titled() -> TestHub {
    with_titles(unread())
}

fn with_titles(hub: TestHub) -> TestHub {
    let titles = [
        ("alder", "Fix the login redirect"),
        ("birch", "Speed up opening a large diff"),
        ("cedar", "Ask before deleting files"),
        (FOCUS, "Show PR state in the sidebar"),
        ("elm", "Retry a failed setup"),
        ("fir", "Read settings from TOML"),
    ];
    for (name, title) in titles {
        if let Some(id) = hub.find_workspace(name) {
            hub.update_workspace(&id, |ws| ws.title = Title::tidied(title));
        }
    }
    hub
}

pub(in super::super) fn chat_world(status: SessionStatus, events: Vec<protocol::event::EventBody>) -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.chat(&focus, status, events);
    hub
}

pub(in super::super) fn attachments() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let shot = pictures::badge(450, true);
    let attached = [
        ("shot-1", "Screenshot 2026-11-01 at 10.24.png", MediaType::Png, shot),
        ("log-1", "layout.log", MediaType::Text, chats::LAYOUT_LOG.as_bytes().to_vec()),
    ];
    let mut carried = Vec::new();
    let mut payloads = Vec::new();
    for (id, name, media_type, data) in attached {
        let size_bytes = u64::try_from(data.len()).unwrap();
        let attachment = Attachment { id: AttachmentId::from(id), name: name.to_string(), media_type, size_bytes };
        carried.push(attachment.clone());
        payloads.push((attachment, data));
    }
    let chat = hub.chat(&focus, SessionStatus::Idle, chats::attached(carried));
    for (attachment, data) in payloads {
        hub.attachments().add_to_session(&chat, &attachment, data);
    }
    hub
}

pub(in super::super) fn read_image() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    // Short enough that the call it opens from stays in sight above it, under the composer.
    let shot = pictures::badge(300, true);
    let size_bytes = u64::try_from(shot.len()).unwrap();
    let image = Attachment {
        id: AttachmentId::from("read-1"),
        name: "image".to_string(),
        media_type: MediaType::Png,
        size_bytes,
    };
    let chat = hub.chat(&focus, SessionStatus::Idle, file_chats::read_image(image.clone()));
    hub.attachments().add_from_agent(&chat, &image, shot);
    hub
}

pub(in super::super) fn made_image() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    let (looked_at, made) = codex_images(&hub);
    let chat = hub.chat(&focus, SessionStatus::Idle, typed_chats::images(looked_at.clone(), made.clone()));
    hub.attachments().add_from_agent(&chat, &looked_at, pictures::signal_board());
    hub.attachments().add_from_agent(&chat, &made, pictures::signal_at_caution());
    hub
}

pub(in super::super) fn codex_images(hub: &TestHub) -> (Attachment, Attachment) {
    let kept = |id: &str, name: &str, bytes: Vec<u8>| {
        let size_bytes = u64::try_from(bytes.len()).unwrap();
        let image =
            Attachment { id: AttachmentId::from(id), name: name.into(), media_type: MediaType::Png, size_bytes };
        hub.attachments().add(image.id.clone(), bytes);
        image
    };
    (
        kept("look-1", "signal-board.png", pictures::signal_board()),
        kept("make-1", "ig_0a1b2c.png", pictures::signal_at_caution()),
    )
}

pub(in super::super) fn videos() -> TestHub {
    let hub = diff();
    worktree::put_videos_in(&hub);
    hub
}

pub(in super::super) fn diff() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    finished_chat(&hub, &focus);
    hub.set_diff(
        &focus,
        GitDiff { base_commit: CommitId::from(patch::BASE_COMMIT), patch: patch::patch(), truncated: false },
    );
    // So the lines git left out of the file the screens open can be shown.
    hub.set_base_file(worktree::OPENED, FileContents::Text { text: worktree::MODEL.to_string(), version: None });
    hub.set_base_file(patch::SPEC, FileContents::Text { text: patch::SPEC_BEFORE.to_string(), version: None });
    hub.add_comment(&DiffComment {
        id: CommentId::from("comment-1"),
        workspace_id: focus,
        path: "crates/protocol/src/model.rs".to_string(),
        side: DiffSide::New,
        line: patch::PULL_REQUEST_LINE,
        text: "Should this say when it was last checked, so a stale state can show as stale?".to_string(),
        created_at_ms: 0,
        rev: Rev::default(),
    });
    hub
}

pub(in super::super) fn setup_failed() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    hub.update_workspace(&focus, |ws| ws.setup = SetupStatus::Failed { code: Some(1) });
    hub.chat(&focus, SessionStatus::Idle, Vec::new());
    hub.set_setup_log(&focus, chats::SETUP_LOG);
    hub
}
