use std::ops::ControlFlow;

use protocol::client::workspaces::WorkspacesClient;
use protocol::comparison::ComparedFile;
use protocol::model::{ChangedFileAt, FileDiff, FileDiffBody, FileVersion, WorkspaceId};

use super::Hub;
use crate::Result;

/// Leave a file that keeps changing for the next summary.
const MOST_READS_AGAIN: usize = 3;

impl Hub {
    /// Blocks until every page arrives. Returns `None` if the file kept changing between pages.
    pub fn read_file_diff(
        &self,
        id: &WorkspaceId,
        at: &ChangedFileAt,
        from: Option<&str>,
        listed: Option<&FileVersion>,
    ) -> Result<Option<FileDiff>> {
        let connection = self.ready()?;
        let mut pages = Pages::default();
        loop {
            let page = connection.workspace_file_diff(id, at, from, pages.line)?;
            if let ControlFlow::Break(diff) = pages.take(page, listed) {
                return Ok(diff);
            }
        }
    }

    /// Reads from the start against the commits resolved for the list. Dropping the future cancels the current
    /// page. Returns `None` if the worktree file kept changing between pages.
    pub async fn read_compared_file(
        &self,
        id: &WorkspaceId,
        file: &ComparedFile,
        listed: Option<&FileVersion>,
    ) -> Result<Option<FileDiff>> {
        let api: WorkspacesClient = self.client();
        let mut pages = Pages::default();
        let round = self.round();
        loop {
            let request = ComparedFile { first_line: pages.line, ..file.clone() };
            let page = api.compared_file(id.clone(), request).await?.into_result()?;
            if self.round() != round {
                return Err(rrpc::Error::Disconnected.into());
            }
            if let ControlFlow::Break(diff) = pages.take(page, listed) {
                return Ok(diff);
            }
        }
    }
}

#[derive(Default)]
struct Pages {
    line: u32,
    first: Option<FileDiff>,
    restarts: usize,
}

impl Pages {
    fn take(&mut self, page: FileDiff, listed: Option<&FileVersion>) -> ControlFlow<Option<FileDiff>> {
        let diff = if let Some(mut first) = self.first.take() {
            // A commit or a deletion has no worktree version. A listed version that disappears during a read
            // means the file changed while git was reading it.
            if page.base_commit != first.base_commit
                || page.version != first.version
                || (first.version.is_none() && listed.is_some())
            {
                return self.restart();
            }
            let FileDiffBody::Patch { patch: whole, next_line } = &mut first.body else { unreachable!() };
            let FileDiffBody::Patch { patch, next_line: next } = page.body else { return self.restart() };
            whole.push_str(&patch);
            *next_line = next;
            first
        } else {
            page
        };
        let FileDiffBody::Patch { next_line: Some(line), .. } = diff.body else {
            return ControlFlow::Break(Some(diff));
        };
        if line <= self.line {
            return self.restart();
        }
        self.line = line;
        self.first = Some(diff);
        ControlFlow::Continue(())
    }

    fn restart(&mut self) -> ControlFlow<Option<FileDiff>> {
        self.line = 0;
        self.restarts += 1;
        if self.restarts > MOST_READS_AGAIN { ControlFlow::Break(None) } else { ControlFlow::Continue(()) }
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::Outcome;
    use protocol::client::v7::ClientToHub;

    use super::*;
    use crate::client::queries::Answering;
    use crate::stand_in_hub;

    fn page(patch: &str, next_line: Option<u32>, version: Option<&str>) -> FileDiff {
        FileDiff {
            base_commit: "base".into(),
            version: version.map(|v| v.to_owned().into()),
            body: FileDiffBody::Patch { patch: patch.into(), next_line },
        }
    }

    #[tokio::test]
    async fn every_page_uses_the_resolved_commits_and_both_paths_of_the_rename() {
        let file = ComparedFile {
            base: "base".into(),
            tip: Some("tip".into()),
            file: "new".into(),
            from: Some("old".into()),
            untracked: false,
            first_line: 0,
        };
        let expected = file.clone();
        let link = Answering(move |request: rrpc::Request| {
            assert_eq!(request.method.name, "Workspaces.compared_file");
            let (id, asked): (WorkspaceId, ComparedFile) = rrpc::decode(&request.input)?;
            assert_eq!(id, WorkspaceId::from("w"));
            assert_eq!(asked, ComparedFile { first_line: asked.first_line, ..expected.clone() });
            let reply = match asked.first_line {
                0 => page("one\ntwo\n", Some(2), None),
                2 => page("three\n", None, None),
                line => panic!("unexpected line {line}"),
            };
            rrpc::encode(Outcome::Response(reply))
        });
        let connection = stand_in_hub::sending_to(ClientToHub::client(link));
        let hub = Hub::caught_up_on(&connection);

        let read = hub.read_compared_file(&"w".into(), &file, None).await.unwrap();

        assert_eq!(read, Some(page("one\ntwo\nthree\n", None, None)));
    }

    #[test]
    fn a_file_that_changes_between_pages_starts_over_and_eventually_gives_up() {
        let mut pages = Pages::default();
        let listed = FileVersion::from("v1".to_string());
        for attempt in 0..=MOST_READS_AGAIN {
            let first = page("first", Some(1), Some("v1"));
            let changed = page("second", None, Some("v2"));

            assert!(pages.take(first, Some(&listed)).is_continue());
            assert_eq!(pages.line, 1);
            let result = pages.take(changed, Some(&listed));

            assert_eq!(pages.line, 0);
            if attempt == MOST_READS_AGAIN {
                assert_eq!(result, ControlFlow::Break(None));
            } else {
                assert!(result.is_continue());
            }
        }
    }
}
