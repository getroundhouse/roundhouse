use protocol::model::{LineCounts, Observation, Observed, Rev};
use test_hub::{HOUR_MS, NOW_MS, TestHub};

use super::super::screens::FOCUS;

/// The screen's workspace's counts are kept current while it shows. The archived one has none, as its worktree is gone.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in super::super) fn with_lines(hub: TestHub) -> TestHub {
    let as_of = |added, removed| Observed::AsOf { value: LineCounts { added, removed }, as_of_ms: NOW_MS - HOUR_MS };
    let lines = [
        ("alder", as_of(37_412, 1_250)),
        ("birch", as_of(48, 0)),
        // cedar's haven't been read.
        (FOCUS, Observed::Current { value: LineCounts { added: 120, removed: 45 } }),
        ("elm", as_of(0, 0)),
        ("fir", as_of(0, 8)),
    ];
    for (name, lines) in lines {
        let workspace_id = hub.find_workspace(name).unwrap();
        hub.observe(Observation::WorkspaceLines { workspace_id, lines, rev: Rev::default() });
    }
    hub
}
