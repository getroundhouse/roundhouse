//! Desktop UI test rules from `docs/standards/testing.md` and `docs/standards/test-levels.md`:
//! - A desktop UI test never waits on bare `ui.session_status() == Some(SessionStatus::Idle)`, which races the
//!   separate transcript feed and can match an earlier turn's `Idle` status.
//! - A desktop UI test file starts a real hub (`Stack::*`) only when listed in [`REAL_HUB_UI_TESTS`] with why it needs
//!   a real hub, worker, or agent; everything else runs on `FakeHub`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::rust_standards::add_rust_files;
use super::workspace::workspace;

/// Desktop UI test files under `apps/desktop/tests/ui/` (outside `support/`) allowed to construct a real `Stack`, as
/// `(path relative to apps/desktop/tests/ui/, why)`. Add a new file here only when it genuinely exercises real hub,
/// worker, or agent behavior that `FakeHub` (`take_record`, `take_observation`, `world.asked`) cannot cover; remove an
/// entry once a file moves completely onto `FakeHub`.
const REAL_HUB_UI_TESTS: &[(&str, &str)] = &[
    ("account_moves.rs", "switches accounts across real hub sessions"),
    (
        "add_project.rs",
        "adds projects by link, by address and from a folder, which FakeHub refuses, and pages a hub's list",
    ),
    ("agent_selection.rs", "starts real hubs with agent configuration"),
    ("all_files.rs", "lists worktree files after agent writes"),
    ("attachments.rs", "sends file attachments through the hub to an agent"),
    ("changes.rs", "exercises real git diffs and comment mutations"),
    ("chats.rs", "creates, closes, reopens, and runs chats on the hub"),
    ("context.rs", "reads live context usage from an agent turn"),
    ("core_loop.rs", "covers end-to-end workspace, agent, comment, PR, and archive flow"),
    ("dictation/comments.rs", "saves dictated diff comments on the hub"),
    ("dictation/composer_going.rs", "tests dictation through hub restart, archive, and agent questions"),
    ("dictation/conversation.rs", "sends spoken prompts through the hub and agent turns"),
    ("dictation/fields.rs", "dictates into fields backed by real hub workspaces and comments"),
    ("dictation/hints.rs", "extracts hint words from a real agent reply and question"),
    ("dictation/holding_space.rs", "sends push-to-talk prompts and answers to an agent"),
    ("dictation/key.rs", "sends dictated prompts through a chat"),
    ("dictation/proposals.rs", "answers proposals with dictated notes on the hub"),
    ("dictation/sent.rs", "records sent dictated prompts, comments, answers, and proposals"),
    ("dictation/what_goes_in.rs", "sends dictated text into chats and diff comments"),
    ("diff_lines.rs", "computes real git worktree line counts and diffs"),
    ("drafts.rs", "persists composer drafts across hub reconnects and conflicts"),
    ("home.rs", "archives and restores workspaces from Home"),
    ("images.rs", "attaches and sends images through the hub"),
    ("kept_while_written.rs", "persists comment and decision drafts across app reopen"),
    ("menu_bar.rs", "stops, starts, and restarts the real hub from the menu bar"),
    ("menus/drawn.rs", "creates a session on the hub via File -> New Chat"),
    ("new_workspace/creating.rs", "creates workspaces and handles hub creation failures"),
    ("new_workspace/given_back.rs", "restores new-workspace draft on hub creation failure"),
    ("new_workspace/kept.rs", "persists new-workspace drafts across reopen and creation"),
    ("notifications.rs", "marks chats read on the hub from system notifications"),
    ("other_hubs.rs", "connects to and switches between real local and remote hubs"),
    ("outline/jumps.rs", "navigates outline across real multi-turn transcripts"),
    ("outline/navigating.rs", "updates outline during real agent turns"),
    ("pairing.rs", "runs pairing handshake against a real hub"),
    ("pickers.rs", "changes mode, model, and effort on a running agent"),
    ("proposal_rounds.rs", "runs multi-round proposals through a real hub and agent"),
    ("proposals.rs", "creates and answers proposals through a real hub"),
    ("pull_requests.rs", "polls pull requests against a GitHub stand-in on a real hub"),
    ("pushing.rs", "pushes git branches through a real hub worker"),
    ("questions.rs", "answers and skips real agent questions"),
    ("queue.rs", "queues follow-up prompts during a running agent turn"),
    ("quitting.rs", "tests quitting with a frozen hub or in-flight prompt RPC"),
    ("reconnecting.rs", "recovers from hub crashes, restarts, and reconnects"),
    ("reply_images.rs", "renders agent replies carrying real image attachments"),
    ("restart_now.rs", "restarts an older hub once idle"),
    ("retrying.rs", "retries failed agent turns on a real hub"),
    ("scrolling/cost.rs", "scrolls multi-turn transcripts from a real hub"),
    ("scrolling/history.rs", "loads paged transcript history from a real hub"),
    ("scrolling/selecting/end.rs", "selects transcript text through a live turn end"),
    ("settings/agents.rs", "connects, renews, and disconnects accounts on the hub"),
    ("settings/changing.rs", "persists hub settings and applies them to running chats"),
    ("settings/git.rs", "saves GitHub settings on the hub"),
    ("settings/git_app.rs", "configures GitHub Apps on the hub"),
    ("settings/git_app_rows.rs", "refreshes GitHub App rows from the hub"),
    ("settings/git_blocked.rs", "verifies hub refusal of blocked GitHub operations"),
    ("settings/git_sign_in.rs", "runs GitHub sign-in flow with the hub watcher"),
    ("settings/tool_server_check.rs", "checks tool servers through the hub"),
    ("settings/tool_server_edit.rs", "edits and saves tool servers on the hub"),
    ("settings/tool_servers.rs", "adds and removes tool servers on the hub"),
    ("settings/tool_sign_in.rs", "runs tool-server OAuth sign-in flow on the hub"),
    ("setup.rs", "runs workspace setup scripts on a real worker"),
    ("sidebar.rs", "archives workspaces, adds repos, and sends drafts from the sidebar"),
    ("sidebar_fold.rs", "unfolds a collapsed project when creating a workspace"),
    ("sidebar_order.rs", "places a newly created workspace note while order holds"),
    ("sidebar_tabs.rs", "switches sidebar tabs after an agent writes files"),
    ("steering.rs", "steers an in-progress agent turn"),
    ("streaming.rs", "streams tokens and cancels a running agent turn"),
    ("subagents.rs", "runs subagent turns and forwards approvals on a real hub"),
    ("terminals/using.rs", "runs real PTY terminals in a workspace worker"),
    ("titles.rs", "generates and updates workspace and chat titles on the hub"),
    ("tool_servers.rs", "reloads tool servers for a running chat"),
    ("tool_use.rs", "approves and denies real agent tool calls"),
    ("tools/opening.rs", "opens files from a real worktree"),
    ("unread.rs", "persists read and unread state on the hub across restarts"),
    ("updating.rs", "checks and applies updates against a real hub"),
    ("waits.rs", "waits on background tasks and deadlines on the hub"),
];

/// Every desktop UI test file outside `apps/desktop/tests/ui/support/`, as `(relative path, full path)`.
fn ui_test_files() -> BTreeMap<String, std::path::PathBuf> {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let ui_dir = root.join("apps/desktop/tests/ui");
    let support_dir = ui_dir.join("support");
    let mut files = Vec::new();
    add_rust_files(&ui_dir, &mut files);
    assert!(
        files.len() > 50,
        "found only {} files under {}, so this isn't looking in the right place",
        files.len(),
        ui_dir.display()
    );
    files
        .into_iter()
        .filter(|path| !path.starts_with(&support_dir))
        .map(|path| (path.strip_prefix(&ui_dir).unwrap().to_string_lossy().replace('\\', "/"), path))
        .collect()
}

/// Whether `code` constructs or calls an associated item on `Stack` (`Stack::…`).
fn uses_stack_constructor(code: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    for (at, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Ident(name) if name == "Stack" => {
                if let [TokenTree::Punct(first), TokenTree::Punct(second), TokenTree::Ident(_), ..] = &tokens[at + 1..]
                    && first.as_char() == ':'
                    && second.as_char() == ':'
                {
                    return true;
                }
            }
            TokenTree::Group(group) => {
                if uses_stack_constructor(group.stream()) {
                    return true;
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
    false
}

/// Whether `tokens` is solely `<ident>.session_status() == Some([…::]SessionStatus::Idle)`.
fn is_bare_idle_expr(tokens: &[TokenTree]) -> bool {
    let tokens = match tokens {
        [rest @ .., TokenTree::Punct(comma)] if comma.as_char() == ',' => rest,
        other => other,
    };
    if let [TokenTree::Group(group)] = tokens
        && group.delimiter() == Delimiter::Brace
    {
        let inner: Vec<TokenTree> = group.stream().into_iter().collect();
        return is_bare_idle_expr(&inner);
    }
    if let [
        TokenTree::Ident(_),
        TokenTree::Punct(dot),
        TokenTree::Ident(method),
        TokenTree::Group(empty_args),
        TokenTree::Punct(eq1),
        TokenTree::Punct(eq2),
        TokenTree::Ident(some),
        TokenTree::Group(some_args),
    ] = tokens
        && dot.as_char() == '.'
        && method == "session_status"
        && empty_args.delimiter() == Delimiter::Parenthesis
        && empty_args.stream().is_empty()
        && eq1.as_char() == '='
        && eq2.as_char() == '='
        && some == "Some"
        && some_args.delimiter() == Delimiter::Parenthesis
    {
        let inner: Vec<TokenTree> = some_args.stream().into_iter().collect();
        return matches!(
            inner.as_slice(),
            [.., TokenTree::Ident(ty), TokenTree::Punct(c1), TokenTree::Punct(c2), TokenTree::Ident(var)]
                if ty == "SessionStatus" && c1.as_char() == ':' && c2.as_char() == ':' && var == "Idle"
        );
    }
    false
}

/// Collects every `.wait(…, |ui| ui.session_status() == Some(SessionStatus::Idle))` call in `code`.
fn bare_idle_waits(code: TokenStream) -> usize {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let mut found = 0;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Ident(name) if name == "wait" => {
                let is_method =
                    matches!(tokens.get(at.wrapping_sub(1)), Some(TokenTree::Punct(p)) if p.as_char() == '.');
                if is_method
                    && let Some(TokenTree::Group(args)) = tokens.get(at + 1)
                    && args.delimiter() == Delimiter::Parenthesis
                {
                    let arg_tokens: Vec<TokenTree> = args.stream().into_iter().collect();
                    let pipes: Vec<usize> = arg_tokens
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| matches!(t, TokenTree::Punct(p) if p.as_char() == '|').then_some(i))
                        .collect();
                    if pipes.len() >= 2 && is_bare_idle_expr(&arg_tokens[pipes[1] + 1..]) {
                        found += 1;
                    }
                }
            }
            TokenTree::Group(group) => found += bare_idle_waits(group.stream()),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
    found
}

#[test]
fn a_desktop_ui_test_never_waits_for_bare_session_status_idle() {
    let mut offenders = Vec::new();
    for (rel, path) in ui_test_files() {
        let tokens: TokenStream = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        let count = bare_idle_waits(tokens);
        if count > 0 {
            offenders.push(format!("{rel} ({count})"));
        }
    }
    assert!(
        offenders.is_empty(),
        "bare `ui.session_status() == Some(SessionStatus::Idle)` waits race the separate transcript feed and earlier \
         turns; use `ui.wait_for_the_turn()`, `ui.wait_for_turn_after(before)`, or `ui.wait_idle_with(...)` (see \
         docs/standards/testing.md): {offenders:#?}"
    );
}

#[test]
fn every_desktop_ui_test_file_using_a_real_hub_is_justified() {
    let mut real_hub = BTreeSet::new();
    for (rel, path) in ui_test_files() {
        let tokens: TokenStream = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        if uses_stack_constructor(tokens) {
            real_hub.insert(rel);
        }
    }
    let allowed: BTreeSet<&str> = REAL_HUB_UI_TESTS.iter().map(|(path, _)| *path).collect();
    assert_eq!(allowed.len(), REAL_HUB_UI_TESTS.len(), "duplicate entries in `REAL_HUB_UI_TESTS`");
    let unexplained: Vec<_> = real_hub.iter().filter(|path| !allowed.contains(path.as_str())).collect();
    assert!(
        unexplained.is_empty(),
        "desktop UI tests open on `FakeHub` (`Ui::open_on`) unless they exercise real hub, worker, or agent behavior \
         (see docs/standards/test-levels.md); move these onto `FakeHub` or document why they need `Stack` in \
         `REAL_HUB_UI_TESTS`: {unexplained:#?}"
    );
    let stale: Vec<_> = allowed.iter().filter(|path| !real_hub.contains(**path)).collect();
    assert!(stale.is_empty(), "these files no longer use `Stack`; remove them from `REAL_HUB_UI_TESTS`: {stale:#?}");
}

#[test]
fn bare_idle_waits_catches_only_bare_idle_predicates() {
    let bad: TokenStream = r#"
        fn t() {
            ui.wait("the turn", |ui| ui.session_status() == Some(SessionStatus::Idle));
            ui.wait("braced", |ui| { ui.session_status() == Some(protocol::model::SessionStatus::Idle) });
        }
    "#
    .parse()
    .unwrap();
    assert_eq!(bare_idle_waits(bad), 2);

    let ok: TokenStream = r#"
        fn t() {
            ui.wait("drawn", |ui| ui.session_status() == Some(SessionStatus::Idle) && ui.turn_drawn_to_its_end());
            ui.wait("file", |ui| ui.session_status() == Some(SessionStatus::Idle) && path.exists());
            ui.wait_for_the_turn();
        }
    "#
    .parse()
    .unwrap();
    assert_eq!(bare_idle_waits(ok), 0);
}

#[test]
fn uses_stack_constructor_ignores_comments_and_finds_associated_calls() {
    let comment_only: TokenStream = "// Stack::new()\nfn t(_stack: &Stack) {}".parse().unwrap();
    assert!(!uses_stack_constructor(comment_only));
    let real: TokenStream = "fn t() { let _ = Stack::start_with(x); }".parse().unwrap();
    assert!(uses_stack_constructor(real));
}
