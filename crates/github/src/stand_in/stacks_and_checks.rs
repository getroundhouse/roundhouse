//! What a test sets of a pull request beyond its state: how many of its checks passed, failed and are still running,
//! and the stack it's in.

use serde_json::{Value, json};

use super::pull_requests::check;

/// Each check is required, the first named `checks`, as `main` requires, and the rest `checks 2` and on, so GitHub
/// tells them apart. Those that passed come first, then those that failed.
#[derive(Clone, Copy)]
pub(super) struct Checked {
    pub(super) passed: usize,
    pub(super) failed: usize,
    pub(super) running: usize,
}

impl Checked {
    pub(super) fn put_in(self, pr: &mut Value, head: &str) {
        let ended =
            std::iter::repeat_n(Some("SUCCESS"), self.passed).chain(std::iter::repeat_n(Some("FAILURE"), self.failed));
        let nodes: Vec<Value> = ended
            .chain(std::iter::repeat_n(None, self.running))
            .enumerate()
            .map(|(at, conclusion)| {
                let mut check = check(head, conclusion.is_some(), 1);
                if at > 0 {
                    check["name"] = json!(format!("checks {}", at + 1));
                }
                if let Some(conclusion) = conclusion {
                    check["conclusion"] = json!(conclusion);
                }
                check
            })
            .collect();
        pr["statusCheckRollup"]["contexts"]["nodes"] = json!(nodes);
        let rollup = match (self.failed, self.running) {
            (0, 0) => "SUCCESS",
            (0, _) => "PENDING",
            _ => "FAILURE",
        };
        pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!(rollup);
        if self.failed > 0 {
            pr["mergeStateStatus"] = json!("BLOCKED");
        }
    }
}

/// Puts `pr`, `number` of `stack`, in it, onto `main`.
pub(super) fn stacked(pr: &mut Value, number: u64, stack: &[u64], member: impl Fn(u64) -> Option<Value>) {
    let entries: Vec<Value> = (1..)
        .zip(stack)
        .map(|(position, &entry)| {
            let pull = match member(entry) {
                Some(pr) => json!({"number": entry, "state": pr["state"], "title": pr["title"], "url": pr["url"],
                    "headRefOid": pr["headRefOid"], "baseRefOid": pr["baseRefOid"],
                    "statusCheckRollup": pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]}),
                None => json!({"number": entry, "state": "OPEN"}),
            };
            json!({"position": position, "pullRequest": pull})
        })
        .collect();
    let position = stack.iter().position(|&entry| entry == number).map_or(0, |at| at + 1);
    pr["stackEntry"] = json!({"position": position});
    pr["stack"] = json!({"id": format!("stack-{}", stack[0]), "baseRefName": "main", "entries": {"nodes": entries, "totalCount": stack.len(),
        "pageInfo": {"hasNextPage": false, "endCursor": null}}});
}
