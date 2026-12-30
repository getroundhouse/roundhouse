#![cfg(test)]

use std::path::PathBuf;

use client_core::{ChatError, ClientError, Connection};
use protocol::attachment::MediaType;
use protocol::client::ErrorCode;
use protocol::client::chat_controls::ChatStatus;
use protocol::client::files::WorkspaceFilePatch;
use protocol::client::prompts::PromptRefusal;
use protocol::event::{EventBody, ExitReason, TurnOutcome};
use protocol::model::{
    AgentKind, ChangedFileAt, ChatId, DiffSide, FileContents, FileDiffBody, FileOpened, FilePage, FilePatched,
    FileVersion, PageLine, TextHash, WorkspaceStatus, WorktreeFile,
};

use crate::support::{
    TestDaemon, assistant_text, commit_settings, git, is_alive, started_pid, wait_for_approval, wait_for_background,
    wait_for_setup, wait_for_status, wait_until,
};

#[test]
fn a_missing_checkout_explains_the_failed_file_list_and_protects_the_remaining_files() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    wait_for_setup(&client, &workspace.id);
    let worktree = PathBuf::from(workspace.path.unwrap());
    let draft = worktree.join("draft");
    std::fs::write(&draft, "mine").unwrap();
    std::fs::rename(daemon.repo(), daemon.path("moved")).unwrap();

    let failed = client.workspace_files(&workspace.id).unwrap_err();
    assert!(
        matches!(failed, ClientError::Api(e) if e.code == ErrorCode::Worker && e.message.contains("project folder is missing"))
    );
    let refused = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(refused, ClientError::Api(e) if e.code == ErrorCode::NeedsForce));
    assert_eq!(std::fs::read_to_string(draft).unwrap(), "mine");

    client.workspace_archive(&workspace.id, true).unwrap();
    assert_eq!(crate::support::workspace(&client, &workspace.id).status, WorkspaceStatus::Archived);
    assert!(!worktree.exists());
}

#[test]
fn archiving_protects_uncommitted_work_keeps_the_branch_and_restoring_brings_it_all_back() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let worktree = PathBuf::from(workspace.path.clone().unwrap());
    crate::support::prompt_and_wait(&client, &chat.id, "tool:echo work > work.txt; say:done");

    let err = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::NeedsForce));
    assert!(worktree.join("work.txt").exists());
    assert_eq!(test_hub::active_workspaces(&client)[0].status, WorkspaceStatus::Ready);
    client.chat_prompt(&chat.id, "say:the agent was left running by the refused archive", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    let started = events.iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count();
    assert_eq!(started, 1);

    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-qm", "the agent's work"]);
    client.workspace_archive(&workspace.id, false).unwrap();
    let archived = crate::support::workspace(&client, &workspace.id);
    assert_eq!(archived.status, WorkspaceStatus::Archived);
    assert!(!worktree.exists());
    // Its files go after the reply, while the hub closes its worker, from where the worker moved them aside. Only the
    // lock that archives beside it share stays.
    let deleting = worktree.with_file_name(".deleting");
    let left = || std::fs::read_dir(&deleting).map(|entries| entries.flatten().map(|e| e.file_name()).collect());
    wait_until("its files to be deleted", || left().is_ok_and(|left: Vec<_>| left == [".lock"]));
    assert_eq!(test_hub::active_workspaces(&client).len(), 0);
    assert_eq!(test_hub::listed_workspaces(&client).workspaces.len(), 1);
    assert!(!git(&daemon.repo(), &["branch", "--list", workspace.branch.as_str()]).is_empty());

    let err = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::Conflict));

    let err = client.chat_prompt(&chat.id, "say:no", None).unwrap_err();
    assert!(matches!(err, ChatError::Refused(PromptRefusal::Other(_))), "{err}");
    let before = daemon.events(&chat.id);
    assert!(before.len() > 3);

    client.workspace_restore(&workspace.id).unwrap();
    assert_eq!(crate::support::workspace(&client, &workspace.id).status, WorkspaceStatus::Ready);
    assert_eq!(std::fs::read_to_string(worktree.join("work.txt")).unwrap(), "work\n");
    client.chat_prompt(&chat.id, "recall", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 3);
    assert!(assistant_text(&events[before.len()..]).contains("tool:echo work"));
}

#[test]
fn archiving_keeps_a_branch_the_agent_renamed_and_restoring_finds_it() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    crate::support::prompt_and_wait(&client, &chat.id, "tool:git branch -m fix-the-login-bug; say:renamed");

    client.workspace_archive(&workspace.id, false).unwrap();
    let archived = crate::support::workspace(&client, &workspace.id);
    assert_eq!(archived.branch.as_str(), "fix-the-login-bug");
    client.workspace_restore(&workspace.id).unwrap();
    let worktree = PathBuf::from(test_hub::workspace_detail(&client, &workspace.id).path.unwrap());
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "fix-the-login-bug");
}

#[test]
fn archiving_warns_before_stopping_a_turn_and_background_work_and_cancels_only_the_turn() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let finished = test_hub::create_chat(&client, &workspace.id, AgentKind::Claude);
    let server = format!("background:{}; say:preview ready", daemon.path("never").display());
    client.chat_prompt(&finished, &server, None).unwrap();
    wait_for_background(&client, &finished);
    let finished_pid = started_pid(&daemon.events(&finished)).unwrap();
    let reply = test_hub::chat_meta(&client, &finished).reading.reply_seq;

    let refused = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(refused.would_lose().unwrap().contains("background work"));
    assert!(is_alive(finished_pid));
    assert!(test_hub::listed_chat(&client, &finished).activity.has_tasks);

    client.chat_prompt(&chat.id, "hang", None).unwrap();
    let mut agent_pid = None;
    wait_until("the tool to start", || {
        let events = daemon.events(&chat.id);
        agent_pid = started_pid(&events);
        agent_pid.is_some() && events.iter().any(|e| matches!(e.body, EventBody::Assistant { .. }))
    });
    std::fs::write(PathBuf::from(workspace.path.clone().unwrap()).join("dirty.txt"), "x").unwrap();
    let refused = client.workspace_archive(&workspace.id, false).unwrap_err();
    let warning = refused.would_lose().unwrap();
    for risk in ["turns in progress", "background work", "uncommitted change"] {
        assert!(warning.contains(risk), "{warning}");
    }
    assert!(is_alive(agent_pid.unwrap()) && is_alive(finished_pid));
    client.workspace_archive(&workspace.id, true).unwrap();
    assert!(!is_alive(agent_pid.unwrap()));
    assert!(!is_alive(finished_pid));
    assert!(!PathBuf::from(workspace.path.unwrap()).exists());
    let chat = test_hub::listed_chat(&client, &chat.id);
    assert_eq!(chat.activity.status, ChatStatus::Stopped);
    assert_cancelled(&daemon, &client, &chat.id);
    let finished = test_hub::listed_chat(&client, &finished);
    assert_eq!(finished.activity.status, ChatStatus::Stopped);
    assert_eq!(test_hub::chat_meta(&client, &finished.id).reading.reply_seq, reply);
    let kept = crate::support::reply_at(&daemon, &finished.id, reply);
    assert!(matches!(kept.body, EventBody::TurnEnded { outcome: TurnOutcome::Success, .. }));
    assert!(!finished.activity.has_tasks);
}

#[test]
fn archiving_leaves_an_approval_open_until_confirmed_then_cancels_the_turn() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace_planning(&client);
    client.chat_prompt(&chat.id, "tool:echo approval", None).unwrap();
    let approval = wait_for_approval(&client, &chat.id);
    wait_for_status(&client, &chat.id, &ChatStatus::WaitingApproval);

    let refused = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(refused.would_lose().unwrap().contains("waiting for approval"));
    assert_eq!(test_hub::listed_chat(&client, &chat.id).activity.status, ChatStatus::WaitingApproval);
    assert_eq!(wait_for_approval(&client, &chat.id), approval);

    client.workspace_archive(&workspace.id, true).unwrap();
    assert_eq!(crate::support::workspace(&client, &workspace.id).status, WorkspaceStatus::Archived);
    let after = test_hub::listed_chat(&client, &chat.id);
    assert_eq!(after.activity.status, ChatStatus::Stopped);
    assert_cancelled(&daemon, &client, &chat.id);
    assert!(test_hub::open_approvals(&client, &chat.id).is_empty());
}

fn assert_cancelled(daemon: &TestDaemon, client: &Connection, chat: &ChatId) {
    let seq = test_hub::chat_meta(client, chat).reading.reply_seq;
    let reply = crate::support::reply_at(daemon, chat, seq);
    // If the agent exits before reporting the cancellation, the requested exit becomes the reply.
    assert!(
        matches!(
            reply.body,
            EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, .. }
                | EventBody::AgentExited { reason: ExitReason::Requested, .. }
        ),
        "unexpected reply: {:?}",
        reply.body
    );
}

/// Taking `a.txt` out of git's index leaves it in the worktree, so it's two files at one path: its deletion, and the
/// untracked file. One file's diff of each is asked for by whether it's untracked.
#[test]
fn per_file_diffs_come_from_the_worker() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let script = "tool:echo changed >> a.txt && echo new > new.txt && git rm -q --cached a.txt";
    crate::support::prompt_and_wait(&client, &chat.id, script);

    let base = git(std::path::Path::new(workspace.path.as_deref().unwrap()), &["rev-parse", "HEAD"]);
    let new = ChangedFileAt { untracked: true, path: "new.txt".into() };
    let new = client.workspace_file_diff(&workspace.id, &new, None, 0).unwrap();
    assert!(matches!(new.body, FileDiffBody::Patch { patch, next_line: None } if patch.contains("+new")));
    for (untracked, holds, lacks) in [(false, "-one", "+changed"), (true, "+changed", "-one")] {
        let at = ChangedFileAt { untracked, path: "a.txt".into() };
        let one = client.workspace_file_diff(&workspace.id, &at, None, 0).unwrap();
        assert_eq!(one.base_commit.as_str(), base.trim());
        assert_eq!(one.version.is_some(), untracked, "only the untracked file is in the worktree");
        let FileDiffBody::Patch { patch, next_line: None } = one.body else { panic!("{one:?}") };
        assert!(patch.contains(holds) && !patch.contains(lacks) && !patch.contains("+new"), "{untracked}: {patch}");
    }
}

#[test]
fn a_client_browses_and_patches_the_worktree_s_files_through_the_hub() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    let script = "tool:mkdir -p src build/out && echo 'fn main() {}' > src/main.rs && echo built > build/out/app.txt \
        && echo build/ >> .gitignore && echo changed > a.txt";
    crate::support::prompt_and_wait(&client, &chat.id, script);
    let changed = ChangedFileAt { untracked: false, path: "a.txt".into() };
    let base = client.workspace_file_diff(&workspace.id, &changed, None, 0).unwrap().base_commit;
    let webm = protocol::fixtures::webm(2000);
    std::fs::write(PathBuf::from(workspace.path.clone().unwrap()).join("board.webm"), &webm).unwrap();

    let files = client.workspace_files(&workspace.id).unwrap();
    let folder = client.workspace_folder_read(&workspace.id, "build/out").unwrap();
    let read = client.workspace_file_read(&workspace.id, "src/main.rs").unwrap();
    let built = client.workspace_file_read(&workspace.id, "build/out/app.txt").unwrap();
    let before = client.workspace_file_read_at(&workspace.id, &base, "a.txt").unwrap();
    let FileOpened::Text(opened) = client.workspace_file_open_at(&workspace.id, &base, "a.txt").unwrap() else {
        panic!("a.txt isn't text");
    };
    let pages = client.workspace_file_pages(&workspace.id, &base, "a.txt", opened.page_lines, &[0]).unwrap();
    let video = client.workspace_file_read(&workspace.id, "board.webm").unwrap();
    let part = client.workspace_file_read_range(&workspace.id, "board.webm", 4, 8).unwrap();
    let edit = "@@ -1 +1 @@\n-fn main() {}\n+fn main() { run(); }\n".to_string();
    let made_from = TextHash::of("fn main() {}\n");
    let patched = client
        .call(WorkspaceFilePatch { id: workspace.id.clone(), path: "src/main.rs".into(), patch: edit, made_from })
        .unwrap();
    let saved = client.workspace_file_read(&workspace.id, "src/main.rs").unwrap();

    assert!(files.paths.iter().any(|path| path == "a.txt"), "a tracked file: {:?}", files.paths);
    assert!(files.paths.iter().any(|path| path == "src/main.rs"), "a new one: {:?}", files.paths);
    assert_eq!(files.folders, [".context", "build"], "ignored ones, by their folders, the worktree's .context too");
    assert_eq!(folder.paths, ["build/out/app.txt"]);
    let version = |text: &str| Some(FileVersion::of(text.as_bytes()));
    let main = FileContents::Text { text: "fn main() {}\n".to_string(), version: version("fn main() {}\n") };
    assert_eq!(read, main.into());
    let ignored = FileContents::Text { text: "built\n".to_string(), version: version("built\n") };
    assert_eq!(built, WorktreeFile { contents: ignored, ignored: true }, "in a folder git ignores");
    let before_read = FileContents::Text { text: "one\n".to_string(), version: None };
    assert_eq!(before, before_read, "as the diff's base has it");
    let one = vec![FilePage { index: 0, lines: vec![PageLine { text: "one".to_string(), cut: None }] }];
    assert_eq!((opened.lines, &opened.pages), (1, &one), "opened to be read in pages, and small enough to come whole");
    assert_eq!(pages.pages, one, "and read a page at a time");
    assert_eq!(video, FileContents::Video { media_type: MediaType::Webm, bytes: 2000 }.into());
    assert_eq!(part.data.as_slice(), &webm[4..12], "and read a part at a time");
    assert_eq!(patched, FilePatched::Applied { version: version("fn main() { run(); }\n") }, "as it now reads");
    let ran = "fn main() { run(); }\n";
    assert_eq!(saved, FileContents::Text { text: ran.to_string(), version: version(ran) }.into(), "and patched");
}

#[test]
fn comments_are_kept_by_the_hub_and_survive_a_restart() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let added = client.comment_add(&workspace.id, "a.txt", DiffSide::New, 1, "Rename this", None).unwrap();
    assert!(client.comment_add(&workspace.id, "a.txt", DiffSide::New, 1, "  ", None).is_err(), "an empty comment");
    drop(client);
    daemon.kill_hub();
    daemon.start_hub();
    let client = daemon.client();
    assert_eq!(test_hub::listed_comments(&client, &workspace.id), vec![added.clone()]);
    client.comment_delete(&added.id).unwrap();
    assert_eq!(test_hub::listed_comments(&client, &workspace.id), vec![]);
}

#[test]
fn a_workspace_whose_name_git_has_takes_its_station_with_a_number_keeping_its_id() {
    let mut daemon = TestDaemon::prepared();
    daemon.make_through_a_provider();
    let client = daemon.client();
    let feed = client_core::RecordsFeed::start(&client);
    let repo = test_hub::add_checkout(&client, &daemon.repo());
    wait_until("the empty directory", || feed.snapshot().workspaces_loaded());
    assert!(feed.snapshot().workspaces().is_empty());
    for name in hub::workspace_names() {
        git(&daemon.repo(), &["branch", &format!("{}/fix", name.to_uppercase())]);
    }

    let made = test_hub::create_workspace(&client, &repo.id).unwrap();

    wait_until(
        "the numbered workspace",
        || matches!(feed.snapshot().workspaces(), [row] if row.id == made.id && row.name == made.name && row.status == WorkspaceStatus::Ready),
    );
    assert_eq!(made.status, WorkspaceStatus::Ready);
    assert!(hub::workspace_names().contains(&made.name.strip_suffix("-2").unwrap()));
    assert_eq!(made.branch.as_str(), format!("{}/start", made.name));
    let made_id = made.instance_id.to_string();
    assert_eq!(daemon.instances_made().iter().filter(|id| *id == &made_id).count(), 1);
    assert_eq!(daemon.tickets_given().iter().filter(|(instance, _)| instance == &made_id).count(), 1);

    // Shutdown finishes recording preflight cleanup after the provider removes its directories.
    daemon.stop_hub();
    let instances = std::fs::read_dir(daemon.path("provider-instances")).unwrap();
    for entry in instances {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            assert_eq!(entry.file_name(), made_id.as_str());
        }
    }
    let paths = daemon.paths();
    let store = hub::store::Store::open(&paths.database, &paths.backups_dir).unwrap();
    let recorded: Vec<_> = store.recorded_instances().unwrap().into_iter().map(|i| (i.id, i.stage)).collect();
    assert_eq!(recorded, [(made.instance_id, hub::store::InstanceStage::Ready)]);
}

#[test]
fn an_archive_refused_for_work_it_would_lose_changes_nothing() {
    let daemon = TestDaemon::start();
    let marker = daemon.path("archived-marker");
    commit_settings(&daemon, &format!("[scripts]\narchive = \"touch {}\"\n", marker.display()));
    let client = daemon.client();
    let (workspace, chat) = daemon.workspace(&client);
    wait_for_setup(&client, &workspace.id);
    crate::support::prompt_and_wait(&client, &chat.id, "say:hello");
    let worktree = PathBuf::from(workspace.path.clone().unwrap());

    git(&worktree, &["checkout", "-q", "--detach"]);
    git(&worktree, &["commit", "-q", "--allow-empty", "-m", "on no branch"]);
    let err = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::NeedsForce));
    assert!(!marker.exists(), "the archive script mustn't run");

    std::fs::write(worktree.join("work.txt"), "work\n").unwrap();
    let err = client.workspace_archive(&workspace.id, false).unwrap_err();
    assert!(matches!(err, ClientError::Api(e) if e.code == ErrorCode::NeedsForce));
    assert!(!marker.exists(), "the archive script mustn't run");

    client.chat_prompt(&chat.id, "say:still here", None).unwrap();
    let events = daemon.wait_for_turn_end(&client, &chat.id, 2);
    let started = events.iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count();
    assert_eq!(started, 1, "the agent mustn't have been stopped");

    client.workspace_archive(&workspace.id, true).unwrap();
    assert!(marker.exists());
    assert!(!worktree.exists());
}

#[test]
fn an_explicit_file_outside_the_worktree_opens_and_saves_on_the_worker() {
    use protocol::client::files::WorkspaceFileRead;
    use protocol::model::FilePath;

    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (workspace, _) = daemon.workspace(&client);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("SKILL.md");
    std::fs::write(&file, "# Before\n").unwrap();
    let absolute = file.to_str().unwrap().to_owned();
    assert!(client.workspace_file_read(&workspace.id, &absolute).is_err());
    let path = FilePath::Outside { absolute };
    let read = client.call(WorkspaceFileRead { id: workspace.id.clone(), path: path.clone() }).unwrap();
    assert!(!read.ignored);
    assert_eq!(read.contents, FileContents::Text { text: "# Before\n".into(), version: None });
    let edit = "@@ -1 +1 @@\n-# Before\n+# After\n".to_string();
    let patched = client
        .call(WorkspaceFilePatch { id: workspace.id, path, patch: edit, made_from: TextHash::of("# Before\n") })
        .unwrap();
    assert_eq!(patched, FilePatched::Applied { version: None });
    assert_eq!(std::fs::read_to_string(file).unwrap(), "# After\n");
}
