use std::collections::{BTreeMap, BTreeSet};

use protocol::client::ApiError;
use protocol::model::{
    CheckFailure, CheckState, CommitId, ObservedCheck, PrState, PullRequestNumber, QueueState, Review, StackMember,
};
use serde_json::Value;

use super::said::{array, changed, incomplete, string};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Metadata {
    pub(super) head: CommitId,
    pub(super) base: CommitId,
    pub(super) destination: String,
    pub(super) dependencies: Vec<PullRequestNumber>,
    pub(super) state: PrState,
    position: Option<u64>,
    number: u64,
    merge_commit: Option<String>,
}

impl Metadata {
    pub(super) fn read(pr: &Value) -> Result<Self, ApiError> {
        let stacked = !pr.get("stack").ok_or_else(incomplete)?.is_null();
        let destination = if stacked { string(&pr["stack"], "baseRefName")? } else { string(pr, "baseRefName")? };
        let position = if stacked { Some(pr["stackEntry"]["position"].as_u64().ok_or_else(incomplete)?) } else { None };
        Ok(Self {
            head: string(pr, "headRefOid")?.into(),
            base: string(pr, "baseRefOid")?.into(),
            destination,
            dependencies: Vec::new(),
            state: serde_json::from_value(pr["state"].clone()).map_err(|_| incomplete())?,
            position,
            number: pr["number"].as_u64().ok_or_else(incomplete)?,
            merge_commit: pr["potentialMergeCommit"]["oid"].as_str().map(str::to_owned),
        })
    }

    pub(super) fn include(&mut self, entries: Vec<Value>) -> Result<Option<Vec<StackMember>>, ApiError> {
        let mut open = BTreeMap::new();
        let mut positions = BTreeSet::new();
        let mut found_self = self.position.is_none();
        for entry in entries {
            let position = entry["position"].as_u64().ok_or_else(incomplete)?;
            if !positions.insert(position) {
                return Err(changed());
            }
            let pr = &entry["pullRequest"];
            let number = pr["number"].as_u64().ok_or_else(incomplete)?;
            let number = PullRequestNumber::try_from(number).map_err(|_| incomplete())?;
            found_self |= self.position == Some(position) && self.number == number.get();
            match pr["state"].as_str() {
                Some("OPEN") => {
                    open.insert(position, (number, member(pr, number)));
                }
                Some("MERGED" | "CLOSED") => {}
                _ => return Err(incomplete()),
            }
        }
        if !found_self {
            return Err(incomplete());
        }
        let Some(at) = self.position else { return Ok(None) };
        self.dependencies = open.range(..at).map(|(_, (number, _))| *number).collect();
        // Missing display fields leave the dependency list usable, but a partial stack would mislead the sidebar.
        Ok(open.into_values().map(|(_, member)| member).collect())
    }
}

fn member(pr: &Value, number: PullRequestNumber) -> Option<StackMember> {
    Some(StackMember {
        state: Some(PrState::Open),
        number,
        title: pr["title"].as_str()?.to_owned(),
        url: pr["url"].as_str()?.to_owned(),
        head: pr["headRefOid"].as_str()?.into(),
        base: pr["baseRefOid"].as_str()?.into(),
        rollup: pr["statusCheckRollup"]["state"].as_str().map(crate::references::checks),
    })
}

/// `visible_contexts` are the names GitHub shows of a branch protection it hides the rest of.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    required: BTreeSet<(String, Option<i64>)>,
    visible_contexts: BTreeSet<String>,
}

impl Policy {
    pub(super) fn include(&mut self, reference: &Value) -> Result<(), ApiError> {
        // The full classic protection can be hidden to non-admins. RefUpdateRule exposes enforced names,
        // but not provider restrictions; only a reported isRequired check can satisfy those fallback names.
        let visible = reference.get("refUpdateRule").ok_or_else(incomplete)?;
        if !visible.is_null() {
            for context in array(visible, "requiredStatusCheckContexts")? {
                self.visible_contexts.insert(context.as_str().ok_or_else(incomplete)?.to_owned());
            }
        }
        let protection = reference.get("branchProtectionRule").ok_or_else(incomplete)?;
        if !protection.is_null() && protection["requiresStatusChecks"].as_bool().ok_or_else(incomplete)? {
            for check in array(protection, "requiredStatusChecks")? {
                self.required.insert((string(check, "context")?, check["app"]["databaseId"].as_i64()));
            }
        }
        for rule in array(&reference["rules"], "nodes")? {
            let enforcement = string(&rule["repositoryRuleset"], "enforcement")?;
            match enforcement.as_str() {
                "DISABLED" | "EVALUATE" => continue,
                "ACTIVE" => {}
                _ => return Err(incomplete()),
            }
            if rule["type"] == "REQUIRED_STATUS_CHECKS" {
                for check in array(&rule["parameters"], "requiredStatusChecks")? {
                    self.required
                        .insert((string(check, "context")?, check["integrationId"].as_i64().filter(|id| *id > 0)));
                }
            }
        }
        Ok(())
    }

    pub(super) fn checks(&self, checks: Vec<ReportedCheck>) -> Vec<ObservedCheck> {
        let mut latest: BTreeMap<(String, String), ReportedCheck> = BTreeMap::new();
        for check in current_runs(checks) {
            let key = (check.check.name.clone(), check.check.source.clone());
            if let Some(old) = latest.get_mut(&key)
                && old.started == check.started
            {
                // With no way to order the results, keep only what both say.
                if old.check.state != check.check.state {
                    old.check.state = CheckState::Unknown;
                }
                if old.check.failure != check.check.failure {
                    old.check.failure = None;
                }
                continue;
            }
            if latest.get(&key).is_none_or(|old| old.started < check.started) {
                latest.insert(key, check);
            }
        }
        let mut out = Vec::new();
        let mut missing = self.required.clone();
        // A visible rule can allow any provider while hidden classic protection is stricter for the same name.
        // Only GitHub's original isRequired answer proves that fallback requirement, before local promotion.
        let mut missing_visible = self.visible_contexts.clone();
        for (_, mut reported) in latest {
            if reported.check.required {
                missing_visible.remove(&reported.check.name);
            }
            for (name, app) in &self.required {
                if *name == reported.check.name
                    && app.is_none_or(|app| {
                        reported.app == Some(app) || (reported.check.source == "status" && reported.check.required)
                    })
                {
                    reported.check.required = true;
                    missing.remove(&(name.clone(), *app));
                }
            }
            out.push(reported.check);
        }
        missing.extend(missing_visible.into_iter().map(|name| (name, None)));
        out.extend(missing.into_iter().map(|(name, app)| ObservedCheck {
            name,
            source: app.map_or_else(|| "required".to_owned(), |app| format!("app:{app}")),
            url: None,
            state: CheckState::Pending,
            required: true,
            failure: None,
        }));
        out
    }
}

/// Leaves out the runs GitHub cancelled for another run of the workflow on the same commit, since the cancelled run's
/// summing-up job fails before the other's starts. Either can be the one cancelled, as both are made in the same
/// second.
fn current_runs(checks: Vec<ReportedCheck>) -> impl Iterator<Item = ReportedCheck> {
    let mut jobs: BTreeMap<(&str, u64, &str), &ReportedCheck> = BTreeMap::new();
    for check in &checks {
        let Some(run) = check.run_number else { continue };
        let job = jobs.entry((&check.check.source, run, &check.check.name)).or_insert(check);
        if job.started < check.started {
            *job = check;
        }
    }
    let mut runs: BTreeMap<(String, u64), bool> = BTreeMap::new();
    for ((source, run, _), job) in jobs {
        *runs.entry((source.to_owned(), run)).or_default() |=
            job.check.failure_reason() == Some(CheckFailure::Cancelled);
    }
    let live: BTreeSet<String> =
        runs.iter().filter(|(_, cancelled)| !**cancelled).map(|((source, _), _)| source.clone()).collect();
    checks.into_iter().filter(move |check| {
        let source = &check.check.source;
        let replaced = |run| runs.get(&(source.clone(), run)) == Some(&true) && live.contains(source);
        !check.run_number.is_some_and(replaced)
    })
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReportedCheck {
    check: ObservedCheck,
    app: Option<i64>,
    started: String,
    /// Tells a workflow's runs apart. A rerun keeps it.
    run_number: Option<u64>,
}

pub(super) fn checks(rollup: &Value, pr: &Value, out: &mut Vec<ReportedCheck>) -> Result<(), ApiError> {
    let revision = string(&rollup["commit"], "oid")?;
    if revision != string(pr, "headRefOid")? && pr["potentialMergeCommit"]["oid"].as_str() != Some(&revision) {
        return Err(changed());
    }
    for check in array(&rollup["contexts"], "nodes")? {
        out.push(check_read(check, &revision)?);
    }
    Ok(())
}

fn check_read(check: &Value, revision: &str) -> Result<ReportedCheck, ApiError> {
    let run = match check["__typename"].as_str() {
        Some("CheckRun") => true,
        Some("StatusContext") => false,
        _ => return Err(incomplete()),
    };
    let commit = if run { &check["checkSuite"]["commit"] } else { &check["commit"] };
    if string(commit, "oid")? != revision {
        return Err(changed());
    }
    let name = string(check, if run { "name" } else { "context" })?;
    // GitHub gives a queued CheckRun no start time. Within its suite keep it pending ahead of older runs,
    // then use its start time once it starts; another suite's creation time orders pushes and workflow reruns.
    let started = if run {
        format!("{}|{}", string(&check["checkSuite"], "createdAt")?, check["startedAt"].as_str().unwrap_or("~"))
    } else {
        string(check, "createdAt")?
    };
    let url = check[if run { "url" } else { "targetUrl" }].as_str().map(str::to_owned);
    let app = check["checkSuite"]["app"]["databaseId"].as_i64();
    let workflow_run = &check["checkSuite"]["workflowRun"];
    let workflow = workflow_run["workflow"]["id"].as_str().unwrap_or("");
    let run_number = if run && !workflow_run.is_null() {
        Some(workflow_run["runNumber"].as_u64().ok_or_else(incomplete)?)
    } else {
        None
    };
    let source = if run { format!("app:{app:?}/workflow:{workflow}") } else { "status".to_owned() };
    let (state, failure) = if run { job(check) } else { status(check) };
    let required = check["isRequired"].as_bool().ok_or_else(incomplete)?;
    let check = ObservedCheck { name, source, url, state, required, failure };
    Ok(ReportedCheck { check, app, started, run_number })
}

fn failed(reason: CheckFailure) -> (CheckState, Option<CheckFailure>) {
    (CheckState::Failed, Some(reason))
}

fn job(check: &Value) -> (CheckState, Option<CheckFailure>) {
    match check["status"].as_str() {
        Some("COMPLETED") => match check["conclusion"].as_str() {
            Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => (CheckState::Passed, None),
            Some("FAILURE") => failed(CheckFailure::Failure),
            Some("TIMED_OUT") => failed(CheckFailure::TimedOut),
            Some("CANCELLED") => failed(CheckFailure::Cancelled),
            Some("ACTION_REQUIRED") => failed(CheckFailure::ActionRequired),
            Some("STALE") => failed(CheckFailure::Stale),
            Some("STARTUP_FAILURE") => failed(CheckFailure::StartupFailure),
            _ => (CheckState::Unknown, None),
        },
        Some("QUEUED" | "IN_PROGRESS" | "REQUESTED" | "WAITING" | "PENDING") => (CheckState::Pending, None),
        _ => (CheckState::Unknown, None),
    }
}

fn status(check: &Value) -> (CheckState, Option<CheckFailure>) {
    match check["state"].as_str() {
        Some("SUCCESS") => (CheckState::Passed, None),
        Some("ERROR") => failed(CheckFailure::StatusError),
        Some("FAILURE") => failed(CheckFailure::StatusFailure),
        Some("PENDING" | "EXPECTED") => (CheckState::Pending, None),
        _ => (CheckState::Unknown, None),
    }
}

/// GitHub leaves `reviewDecision` empty where the repository asks for no review.
pub(crate) fn review(pr: &Value) -> Result<Review, ApiError> {
    serde_json::from_value(pr["reviewDecision"].as_str().unwrap_or("").into()).map_err(|_| incomplete())
}

pub(crate) fn queue(pr: &Value) -> Result<Option<QueueState>, ApiError> {
    let entry = pr.get("mergeQueueEntry").ok_or_else(incomplete)?;
    if entry.is_null() {
        return Ok(None);
    }
    serde_json::from_value(entry["state"].clone()).map(Some).map_err(|_| incomplete())
}

/// In milliseconds since the epoch, from a time such as `2026-01-01T00:00:00Z`.
pub(crate) fn time(value: &Value) -> Result<i64, ApiError> {
    value.as_str().ok_or_else(incomplete)?.parse().map(jiff::Timestamp::as_millisecond).map_err(|_| incomplete())
}
