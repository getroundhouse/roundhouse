//! Which folder a hub says a new workspace's worktree is. `worker_calls.rs` spells out the rest of each request that
//! carries the folder, with a folder of the workspace's name.

use protocol::frame;
use protocol::worker::{NamesGitHas, PrepareWorkspace, RepoSource, Request as _, WorkerRequest, WorktreeFolder};

use super::worker_calls::asked;

fn checkout() -> RepoSource {
    RepoSource::Checkout { path: "/r".into() }
}

/// A folder of the workspace's name isn't sent, so such a request has the form it had before a hub sent a folder.
#[test]
fn a_worktree_s_folder_is_sent_only_where_it_s_the_repository_s_folder() {
    for (folder, said) in [(WorktreeFolder::Workspace, ""), (WorktreeFolder::Repository, r#","folder":"repository""#)] {
        let names = NamesGitHas { repo_name: "r".into(), source: checkout(), folder };
        let prepare = PrepareWorkspace {
            repo_name: "r".into(),
            source: checkout(),
            workspace_name: "aspen".into(),
            branch: "aspen".into(),
            base_ref: None,
            folder,
        };

        let source = r#""repo_name":"r","source":{"kind":"checkout","path":"/r"}"#;
        asked(names.into_request(), &format!(r#"{{"method":"names_git_has",{source}{said}}}"#));
        let rest = r#""workspace_name":"aspen","branch":"aspen","base_ref":null"#;
        asked(prepare.into_request(), &format!(r#"{{"method":"prepare_workspace",{source},{rest}{said}}}"#));
    }
}

/// The worker refuses a folder it can't read, rather than make the worktree in another folder.
#[test]
fn a_folder_this_build_doesnt_know_isnt_read() {
    let newer = br#"{"id":7,"request":{"method":"prepare_workspace","repo_name":"r","source":{"kind":"checkout","path":"/r"},"workspace_name":"b","branch":"b","base_ref":null,"folder":"volume"}}"#;

    let call = frame::read_call::<WorkerRequest>(newer).unwrap();

    assert!((call.id, call.request.is_err()) == (7, true), "{call:?}");
}
