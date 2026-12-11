//! A desktop UI test never waits on bare `ui.session_status() == Some(SessionStatus::Idle)`, which races the separate
//! transcript feed and can match an earlier turn's `Idle` status.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::rust_standards::add_rust_files;
use super::workspace::workspace;

/// The desktop UI test files allowed a real `TestDaemon`, as `(path relative to apps/desktop/tests/ui/, why)`. A file
/// goes here only when it needs real processes, git worktrees, or an agent that `test-hub` doesn't run, and comes off
/// once it can.
const REAL_HUB_UI_TESTS: &[(&str, &str)] = &[
    ("all_files.rs", "tests file opens across real hub stop/restart and real disk save with SIGSTOP/SIGKILL"),
    ("core_loop.rs", "keeps the full end-to-end smoke test through real daemon, git, worker, and fake-claude"),
    ("dictation/composer_going.rs", "tests dictation through hub restart and loss"),
    ("menu_bar.rs", "stops, starts, and restarts the real hub from the menu bar"),
    ("other_hubs.rs", "connects to and switches between real local and remote hubs"),
    ("pairing.rs", "runs real local-to-remote iroh pairing handshake against real hubs"),
    ("reconnecting.rs", "recovers from real hub crashes, restarts, and reconnects"),
    ("restart_now.rs", "restarts an older hub daemon once idle"),
    ("settings/tool_servers.rs", "keeps unsent tool-server panel input across real hub loss and daemon restart"),
    ("setup.rs", "runs workspace setup scripts on a real worker"),
    ("terminals/using.rs", "runs real PTY terminals in a workspace worker"),
    ("unread.rs", "persists read and unread state on the real hub across daemon restarts"),
];

/// As `(relative path, full path)`.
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

fn uses_test_daemon_constructor(code: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    for (at, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Ident(name) if name == "TestDaemon" => {
                if let [TokenTree::Punct(first), TokenTree::Punct(second), TokenTree::Ident(_), ..] = &tokens[at + 1..]
                    && first.as_char() == ':'
                    && second.as_char() == ':'
                {
                    return true;
                }
            }
            TokenTree::Group(group) => {
                if uses_test_daemon_constructor(group.stream()) {
                    return true;
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
    false
}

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
        if uses_test_daemon_constructor(tokens) {
            real_hub.insert(rel);
        }
    }
    let allowed: BTreeSet<&str> = REAL_HUB_UI_TESTS.iter().map(|(path, _)| *path).collect();
    assert_eq!(allowed.len(), REAL_HUB_UI_TESTS.len(), "duplicate entries in `REAL_HUB_UI_TESTS`");
    let unexplained: Vec<_> = real_hub.iter().filter(|path| !allowed.contains(path.as_str())).collect();
    assert!(
        unexplained.is_empty(),
        "desktop UI tests open on `test-hub` (`Ui::open_on`) unless they need real processes, git worktrees, or an \
         agent (see docs/standards/test-levels.md); move these onto `Ui::open_on` or document why they need \
         `TestDaemon` in `REAL_HUB_UI_TESTS`: {unexplained:#?}"
    );
    let stale: Vec<_> = allowed.iter().filter(|path| !real_hub.contains(**path)).collect();
    assert!(
        stale.is_empty(),
        "these files no longer use `TestDaemon`; remove them from `REAL_HUB_UI_TESTS`: {stale:#?}"
    );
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
fn uses_test_daemon_constructor_ignores_comments_and_finds_associated_calls() {
    let comment_only: TokenStream = "// TestDaemon::new()\nfn t(_daemon: &TestDaemon) {}".parse().unwrap();
    assert!(!uses_test_daemon_constructor(comment_only));
    let real: TokenStream = "fn t() { let _ = TestDaemon::start_with(x); }".parse().unwrap();
    assert!(uses_test_daemon_constructor(real));
}
