use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::event::TaskKind;
use protocol::model::{
    AgentKind, ChangeStatus, ChangedFile, FollowNews, RevisionNumber, Seq, SetupStatus, StartedBy, WorkspaceStatus,
};
use protocol::prompt::PromptFrom;
use protocol::worker::reads::*;
use serde_json::{Value, json};

use super::values::size;
use super::{chats, files, transcript, workspaces};

fn standing() -> ChatStanding {
    ChatStanding {
        chat: "s".into(),
        title: None,
        agent: AgentKind::Claude,
        status: ChatStatus::Idle,
        closed_at_ms: None,
        queue_held: false,
        resumes_on_tasks_end: false,
        cancelled: false,
        background: vec![],
    }
}

fn one(content: PartContent) -> Option<Value> {
    let p = PartRead { seq: Seq::new(7), at_ms: 1, content };
    let turn =
        TurnRead { end: TurnEnd::NotRecorded, end_seq: None, context_before: None, ended_at_ms: None, parts: vec![p] };
    transcript::transcript(TranscriptRead { chat: "s".into(), title: None, turns: vec![turn], earlier: true })
}

#[test]
fn one_oversized_part_keeps_the_start_of_a_prompt_or_the_end_of_a_reply() {
    let text = format!("first{}last", "⛵\"\n".repeat(5000));
    let prompt =
        one(PartContent::Prompt { from: PromptFrom::Person, text: text.clone(), files: vec!["a".into(), "b".into()] })
            .unwrap();
    let reply = one(PartContent::Reply { text: text.clone() }).unwrap();
    for body in [&prompt, &reply] {
        assert!(size(body) <= TARGET_ANSWER_BYTES);
        assert_eq!(body["before"], 7);
        let part = &body["turns"][0]["parts"][0];
        assert_eq!(part["at"], "1970-01-01T00:00:00.001Z");
        let kept = part["text"].as_str().unwrap();
        assert_eq!(part["omitted_chars"], text.chars().count() - kept.chars().count());
        if part["kind"] == "prompt" {
            assert_eq!(part["files"], json!(["a", "b"]));
            assert!(kept.starts_with("first"));
        } else {
            assert!(kept.ends_with("last"));
        }
    }
}

#[test]
fn a_part_from_a_newer_hub_cannot_be_mistaken_for_a_turn_the_agent_started() {
    assert_eq!(one(PartContent::Unknown), None);
}

#[test]
fn a_fresh_retry_comes_from_roundhouse() {
    let body =
        one(PartContent::Prompt { from: PromptFrom::FreshContext, text: "Continue".into(), files: vec![] }).unwrap();
    assert_eq!(body["turns"][0]["parts"][0]["from"], "roundhouse");
}

#[test]
fn follow_news_has_links_and_fields_instead_of_repeated_prose() {
    let news = FollowNews::PromptTaken {
        chat_follow_id: None,
        workspace: "w".into(),
        session: "b".into(),
        setup: SetupStatus::Failed { code: Some(1) },
    };
    let from = PromptFrom::Follow { follow: "f".into(), news };
    let body = one(PartContent::Prompt { from, text: "hidden text".into(), files: vec![] }).unwrap();
    assert_eq!(
        body["turns"][0]["parts"][0],
        json!({"kind":"prompt","at":"1970-01-01T00:00:00.001Z","from":"roundhouse",
        "follow_id":"f","happened":"prompt_taken","workspace":"roundhouse://workspace/w",
        "chat":"roundhouse://chat/b","setup":{"state":"failed","exit_code":1},"follow_ended":true})
    );
}

fn large_proposal() -> PendingRead {
    let mut proposed = protocol::fixtures::proposal("p").current.proposed;
    proposed.context = "long".repeat(3000);
    PendingRead {
        at: ProposalAt { proposal: "p".into(), revision: RevisionNumber(2) },
        proposed,
        changed: String::new(),
        previous: None,
    }
}

#[test]
fn a_large_chat_keeps_every_link_and_the_failure_explanation() {
    let failure = FailureRead {
        kind: FailureKind::AgentExited,
        message: Some("é".repeat(501)),
        exit_code: Some(2),
        signal: None,
        interrupted: true,
    };
    let read = ChatRead {
        workspace: "w".into(),
        started_by: StartedBy::Person,
        standing: ChatStanding {
            status: ChatStatus::Failed,
            queue_held: true,
            background: vec![TaskKind::Wait; 2],
            ..standing()
        },
        failure: Some(failure),
        proposals: vec![large_proposal()],
        queued: vec![
            QueuedRead {
                id: "q/1".into(),
                from: PromptFrom::Person,
                text: "a".repeat(3000),
                files: vec!["x".into()],
                compaction: false,
            },
            QueuedRead {
                id: "news".into(),
                from: PromptFrom::Follow {
                    follow: "f".into(),
                    news: FollowNews::StoppedByPerson { workspace: Some("w".into()), pull_requests: vec![] },
                },
                text: "line for the app".into(),
                files: vec![],
                compaction: false,
            },
        ],
        follows: vec![],
        waiting: vec![ApprovalRead::Plan { plan: "long".repeat(4000), file: None }],
    };
    let body = chats::chat(&read, false);
    assert!(size(&body) <= TARGET_ANSWER_BYTES);
    assert_eq!(body["failure"]["omitted_chars"], 1);
    assert_eq!(body["background"]["wait"], 2);
    assert_eq!(body["queued"][0]["queued_prompt_id"], "q/1");
    assert_eq!(body["queued"][0]["omitted_chars"], 1000);
    let news = &body["queued"][1];
    assert_eq!(news["follow_id"], "f");
    assert_eq!(news["queued_prompt_id"], "news");
    assert_eq!(news["happened"], "stopped_by_person");
    assert_eq!(news["follow_ended"], true);
    assert!(news["instruction"].as_str().unwrap().contains("unless the person asks"));
    assert!(news.get("text").is_none());
    assert_eq!(body["pending_proposals"][0]["details_omitted"], true);
    assert_eq!(body["pending_proposals"][0]["revision"], 2);
    assert!(body["waiting_on"][0]["omitted_chars"].as_u64().unwrap() > 0);
    assert!(body.get("follows").is_none());
}

#[test]
fn list_continuation_includes_both_hub_and_worker_overflow_and_keeps_nested_chats() {
    let mut w = WorkspaceRead {
        project: Some(ProjectSummary { id: "p".into(), name: "site".into() }),
        workspace: "a".into(),
        name: "name".into(),
        title: None,
        branch: "main".into(),
        base: None,
        repository: None,
        started_by: StartedBy::Person,
        state: WorkspaceStatus::Ready,
        archived_at_ms: None,
        setup: SetupStatus::Succeeded,
        chats: vec![ChatSummary { standing: standing(), waits: vec![], pending: vec![] }; 250],
        followed_by_you: vec![],
        pull_request: CachedPullRequest::Absent,
    };
    let first = w.clone();
    w.workspace = "b".into();
    let body = workspaces::list(&WorkspacesListed { total: 5, matched: 4, workspaces: vec![first, w], remaining: 2 });
    assert_eq!(body["before"], "roundhouse://workspace/a");
    assert_eq!(body["remaining"], 3);
    assert_eq!(body["workspaces"][0]["chats"].as_array().unwrap().len(), 250);
    assert_eq!(body["workspaces"][0].get("pull_request"), Some(&Value::Null));
}

fn file(path: &str, selected: Option<usize>) -> FileRead {
    let file = ChangedFile {
        path: path.into(),
        status: ChangeStatus::Modified,
        lines: None,
        name_not_utf8: false,
        version: None,
        from: None,
    };
    FileRead { file, patch: PatchRead::TooLarge, selected }
}

fn diff(files: Vec<FileRead>, ask: &ReadWorkspaceDiff) -> Value {
    let page = DiffPage {
        observed_at_ms: 1,
        base_commit: "c".into(),
        total_files: u64::try_from(files.len()).unwrap(),
        lines: protocol::model::LineCounts::default(),
        files,
        remaining: 0,
    };
    let diff = DiffRead { workspace: "w".into(), base: "HEAD".into(), machine: None, page: Some(page) };
    let result = WorkspaceDiffRead::Read { diff: Box::new(diff) };
    let tagged = protocol::worker::AskReply::WorkspaceDiffRead(result.clone());
    let serialized = serde_json::to_string(&tagged).unwrap();
    assert_eq!(serde_json::from_str::<protocol::worker::AskReply>(&serialized).unwrap(), tagged);
    files::diff(result, ask).unwrap()
}

#[test]
fn a_page_of_lossy_names_continues_the_occurrence_count_and_never_returns_a_patch() {
    let mut entry = file("�", None);
    entry.file.name_not_utf8 = true;
    entry.patch = PatchRead::InvalidPathEncoding;
    let pos = FilePosition::Listed { path: "�".into(), untracked: false, occurrence: 50 };
    let ask = ReadWorkspaceDiff {
        workspace: "w".into(),
        paths: vec![],
        after: Some(DiffPosition { base_commit: "c".into(), position: pos }),
    };
    let page = diff(vec![entry; 400], &ask);
    let n = page["files"].as_array().unwrap().len();
    assert!(n > 0 && size(&page) <= TARGET_ANSWER_BYTES);
    assert_eq!(page["remaining"], 400 - n);
    assert_eq!(page["after"]["occurrence"], 50 + n);
    assert_eq!(page["files"][0]["patch_omitted"], "invalid_path_encoding");
}

#[test]
fn a_selected_path_keeps_both_changes_together_and_its_patch_stops_at_a_line_boundary() {
    let mut first = file("one", Some(1));
    first.file.status = ChangeStatus::Deleted;
    first.patch = PatchRead::Text { patch: "-line\n".repeat(6000), omitted_lines: 0 };
    let mut second = file("one", Some(1));
    second.file.status = ChangeStatus::Untracked;
    second.patch = PatchRead::Binary;
    let ask = ReadWorkspaceDiff { workspace: "w".into(), paths: vec!["one".into(), "two".into()], after: None };
    let page = diff(vec![first, second, file("two", Some(2))], &ask);
    assert!(size(&page) <= TARGET_ANSWER_BYTES);
    assert_eq!(page["after"], json!({"base_commit":"c","paths_read":1}));
    assert_eq!(page["files"].as_array().unwrap().len(), 2);
    let patch = &page["files"][0];
    let kept = patch["patch"].as_str().unwrap();
    assert!(kept.ends_with('\n'));
    assert_eq!(patch["omitted_lines"], 6000 - kept.lines().count());
    assert_eq!(page["files"][1]["patch_omitted"], "binary");
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        cases: 48,
        ..Config::default()
    })]

    #[test]
    fn following_every_page_keeps_each_group_once_in_order(
        lengths in proptest::collection::vec(1_usize..1650, 1..14)
    ) {
        let groups: Vec<_> = lengths.iter().enumerate().map(|(i, n)| {
            [json!({"index":i}), json!({"text":"⛵\"\n".repeat(*n)})]
        }).collect();
        let mut start = 0;
        loop {
            let candidates = groups.iter().enumerate().skip(start).map(|(i, group)| {
                let next = (i + 1 < groups.len()).then(|| json!({"after":i + 1, "remaining":groups.len() - i - 1}));
                (group.clone(), next)
            });
            let page = super::pages::page(json!({"id":"w"}), |body| &mut body["files"], candidates);
            let end = page["after"].as_u64().map_or(groups.len(), |n| usize::try_from(n).unwrap());
            prop_assert!(end > start && end <= groups.len());
            prop_assert_eq!(page["files"].as_array().unwrap(), &groups[start..end].as_flattened());
            prop_assert!(size(&page) <= TARGET_ANSWER_BYTES || end == start + 1);
            if end == groups.len() {
                prop_assert!(page.get("after").is_none() && page.get("remaining").is_none());
                break;
            }
            prop_assert_eq!(&page["remaining"], groups.len() - end);
            start = end;
        }
    }
}

#[test]
fn transcript_pages_drop_whole_turns_then_whole_parts_and_keep_conversation_order() {
    let turn = |start, count| TurnRead {
        end: TurnEnd::Success,
        end_seq: Some(Seq::new(start + count)),
        context_before: None,
        ended_at_ms: None,
        parts: (start..start + count)
            .map(|n| PartRead {
                seq: Seq::new(n),
                at_ms: 1,
                content: PartContent::Passage { text: format!("{n}{}", "⛵".repeat(1200)) },
            })
            .collect(),
    };
    let read = |turns| {
        transcript::transcript(TranscriptRead { chat: "s".into(), title: None, turns, earlier: false }).unwrap()
    };

    let two = read(vec![turn(1, 1), turn(3, 1), turn(5, 1)]);
    assert!(size(&two) <= TARGET_ANSWER_BYTES);
    assert_eq!(two["before"], 3);
    assert_eq!(two["turns"].as_array().unwrap().len(), 2);
    assert!(two["turns"][0]["parts"][0]["text"].as_str().unwrap().starts_with('3'));
    assert!(two["turns"][1]["parts"][0]["text"].as_str().unwrap().starts_with('5'));

    let split = read(vec![turn(1, 1), turn(3, 4)]);
    assert!(size(&split) <= TARGET_ANSWER_BYTES);
    assert_eq!(split["before"], 5);
    assert_eq!(split["turns"].as_array().unwrap().len(), 1);
    let parts = split["turns"][0]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(parts[0]["text"].as_str().unwrap().starts_with('5'));
    assert!(parts[1]["text"].as_str().unwrap().starts_with('6'));
}

#[test]
fn a_search_page_continues_from_the_last_hit_that_fit_even_when_the_hub_sent_every_hit() {
    let hits: Vec<_> = (1..=20)
        .rev()
        .map(|seq| TranscriptHit {
            project: Some(ProjectSummary { id: "p".into(), name: "site".into() }),
            position: SearchPosition { at_ms: 123, chat: "c".into(), seq: Seq::new(seq) },
            workspace: "w".into(),
            kind: MessageKind::Reply,
            from: Speaker::Agent,
            snippet: "🛠".repeat(250),
            context_before: Seq::new(seq + 1),
        })
        .collect();
    let page = TranscriptMatches { hits, earlier: false };
    let body = super::search::results(&page).unwrap();
    assert_eq!(body["hits"][0]["get_transcript_before"], 21);
    let n = body["hits"].as_array().unwrap().len();
    assert!((1..20).contains(&n));
    assert!(size(&body) <= TARGET_ANSWER_BYTES);
    let params = json!({"arguments":{"query":"🛠","before":body["before"], "kind":"reply","from":"agent",
                                     "since":"1970-01-01T01:00:00.000001+01:00","until":"1970-01-01T00:00:01Z"}});
    let schema = super::schemas::search();
    let request =
        super::input::Input::read(params.as_object().unwrap(), &schema["inputSchema"]).unwrap().search(None).unwrap();
    assert_eq!(request.before.as_ref(), Some(&page.hits[n - 1].position));
    assert_eq!((request.since_ms, request.until_ms), (Some(1), Some(1000)));
    assert_eq!(request.chat, None);
    assert_eq!(request.from, Some(Speaker::Agent));
    assert_eq!(request.kind, Some(MessageKind::Reply));
    let empty = super::search::results(&TranscriptMatches { hits: vec![], earlier: false });
    assert_eq!(empty, Some(json!({"hits":[]})));
}
