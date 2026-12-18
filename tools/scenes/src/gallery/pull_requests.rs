use protocol::model::{Local, OwnPullRequest};

/// Each state changes one thing about it.
pub fn open() -> OwnPullRequest {
    let mut pull_request = protocol::fixtures::pull_request(327);
    let about = &mut pull_request.summary.said.about;
    about.url = "https://example.com/pull/327".to_string();
    about.title = "Queue prompts with Cmd-Enter".to_string();
    checked(OwnPullRequest { pull_request, local: Local::default() }, 9, 0, 0)
}

pub fn checked(own: OwnPullRequest, passed: usize, failed: usize, pending: usize) -> OwnPullRequest {
    OwnPullRequest { pull_request: protocol::fixtures::checked(own.pull_request, passed, failed, pending), ..own }
}
