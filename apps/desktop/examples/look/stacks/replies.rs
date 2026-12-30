//! The Look workspaces exercise the app's real comparison controls against a stand-in worker.
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use protocol::comparison::{BaseChoices, Compared, LocalBase};
use protocol::worker::{AdvanceBase, Compare, CompareFile, ReadBases};
use test_hub::{TestHub, WorkerAnswer, file_diff_of_diff, summary_of_diff};

use super::cases::Case;
use super::files;

pub(super) fn install(hub: &TestHub, cases: HashMap<String, Case>) {
    let updated = Arc::new(AtomicBool::new(false));
    let write = updated.clone();
    let worker = hub.worker(&hub.find_workspace("local-clone").unwrap());
    hub.on_worker_request(move |_: &AdvanceBase| {
        write.store(true, Ordering::SeqCst);
        let diff = files::diff(Case::Folder, "main", None, true);
        worker.set_changes(summary_of_diff(&diff));
        worker.set_diff(diff);
        Some(WorkerAnswer::Now(Ok(())))
    });
    let reads = cases.clone();
    let local = updated.clone();
    hub.on_worker_request(move |request: &ReadBases| {
        let case = reads.get(&request.path)?;
        let query = request.query.to_lowercase();
        let matches = |names: &[&str]| names.iter().filter(|n| n.contains(&query)).map(ToString::to_string).collect();
        let advanced = *case == Case::Folder && local.load(Ordering::SeqCst);
        let mut choices = BaseChoices {
            default: Some(case.root().into()),
            branches: matches(&["checks-api"]),
            tags: matches(&["v1.4.0"]),
            commit: (query.len() >= 4 && "b73d20a".starts_with(&query)).then(|| format!("{:0<40}", "b73d20a").into()),
            ..Default::default()
        };
        if *case == Case::Offline {
            choices.branches = matches(&["main", "checks-api", "release"]);
        } else {
            choices.remotes = matches(&["origin/main", "origin/release", "origin/checks-api"]);
        }
        if matches!(case, Case::Blocked | Case::Folder) {
            choices.branches = matches(&["main", "checks-api"]);
            choices.local = Some(LocalBase {
                branch: "main".into(),
                head: if advanced { "new" } else { "old" }.into(),
                upstream: "new".into(),
                ahead: u32::from(*case == Case::Blocked),
                behind: if advanced { 0 } else { 24 },
                in_use: false,
            });
        }
        Some(WorkerAnswer::Now(Ok(choices)))
    });
    let patches = Arc::new(Mutex::new(HashMap::new()));
    let store = patches.clone();
    hub.on_worker_request(move |request: &Compare| {
        let case = *cases.get(&request.path)?;
        let range = &request.range;
        let base = range.base.splitn(3, '/').nth(2).unwrap_or(&range.base);
        let tip = range.tip.as_ref().and_then(|id| u8::from_str_radix(id.as_str(), 16).ok());
        let diff = files::diff(case, base, tip, case == Case::Folder && updated.load(Ordering::SeqCst));
        let summary = summary_of_diff(&diff);
        store.lock().insert(diff.base_commit.clone(), diff);
        Some(WorkerAnswer::Now(Ok(Compared { summary, tip: range.tip.clone() })))
    });
    hub.on_worker_request(move |request: &CompareFile| {
        let patches = patches.lock();
        let reply = file_diff_of_diff(patches.get(&request.file.base)?, &request.file.file);
        Some(WorkerAnswer::Now(Ok(reply)))
    });
}
