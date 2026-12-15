use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::build::Run;
use crate::log::Unit;

pub(crate) const OBSERVATIONS: usize = 14;
pub(crate) const BUDGET_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(crate) struct Night {
    #[serde(flatten)]
    pub(crate) run: Run,
    pub(crate) peaks: BTreeMap<String, u64>,
    pub(crate) flags: BTreeMap<String, Increase>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Increase {
    #[serde(rename = "reference")]
    pub(crate) reference_bytes: u64,
    pub(crate) before: String,
    pub(crate) confirmed: bool,
}

pub(crate) type Ranking<'a> = Vec<(String, &'a Unit)>;

// A feature can produce another compilation of the same target. Keep the largest for comparisons, and all in the JSON.
pub(crate) fn largest(units: &[Unit], workspace: bool) -> Ranking<'_> {
    let mut targets = BTreeMap::new();
    for row in units.iter().filter(|u| u.workspace == workspace) {
        let largest = targets.entry(row.label()).or_insert(row);
        if row.peak_bytes > largest.peak_bytes {
            *largest = row;
        }
    }
    let mut ranked: Vec<_> = targets.into_iter().collect();
    ranked.sort_by_key(|(_, row)| std::cmp::Reverse(row.peak_bytes));
    ranked
}

impl Night {
    pub(crate) fn new(run: Run, targets: &Ranking<'_>, history: &[Self]) -> Self {
        let peaks = targets.iter().map(|(name, unit)| (name.clone(), unit.peak_bytes)).collect();
        let flags = targets
            .iter()
            .filter_map(|(name, unit)| {
                let increase = increase(name, unit.peak_bytes, history)?;
                Some((name.clone(), increase))
            })
            .collect();
        Self { run, peaks, flags }
    }

    // Notify once after observation ends, then only for new confirmations. A closed issue stays closed for a
    // continuing regression.
    pub(crate) fn should_notify(&self, history: &[Self]) -> bool {
        history.len() >= OBSERVATIONS
            && self.flags.iter().any(|(name, flag)| {
                flag.confirmed
                    && (history.len() == OBSERVATIONS
                        || !history
                            .last()
                            .and_then(|night| night.flags.get(name))
                            .is_some_and(|previous| previous.confirmed))
            })
    }
}

fn increase(name: &str, peak: u64, history: &[Night]) -> Option<Increase> {
    if peak <= BUDGET_BYTES {
        return None;
    }
    let last = history.last()?;
    let prior = last.flags.get(name);
    // Freeze the reference while the peak stays high. Comparing two high nights to each other would hide the jump.
    let (reference_bytes, before) = if let Some(flag) = prior {
        (flag.reference_bytes, &flag.before)
    } else {
        let mut recent: Vec<_> =
            history.iter().rev().take(7).filter_map(|night| night.peaks.get(name).copied()).collect();
        recent.sort_unstable();
        let middle = recent.len().saturating_sub(1) / 2;
        (recent.get(middle).copied().unwrap_or(0), &last.run.sha)
    };
    if reference_bytes > BUDGET_BYTES
        && (peak.saturating_sub(reference_bytes) < 256 * 1024 * 1024
            || u128::from(peak) * 10 < u128::from(reference_bytes) * 11)
    {
        return None;
    }
    Some(Increase { reference_bytes, before: before.clone(), confirmed: prior.is_some() })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn new_crossings_and_increases_meeting_both_thresholds_count() {
        const MIB: u64 = 1024 * 1024;
        for (baseline, delta, flagged) in [
            (BUDGET_BYTES, 0, false),
            (BUDGET_BYTES, 1, true),
            (3072 * MIB, 256 * MIB, false),
            (2100 * MIB, 255 * MIB, false),
            (2100 * MIB, 256 * MIB, true),
            (3000 * MIB, 300 * MIB, true),
        ] {
            let night: Night = serde_json::from_value(json!({
                "date":"2026-01-01","sha":"base","toolchain":"compiler","seconds":1,"anonymous":100,
                "peaks":{"app":baseline},"flags":{}
            }))
            .unwrap();
            let history = [night];
            assert_eq!(increase("app", baseline + delta, &history).is_some(), flagged);
            assert!(increase("added", BUDGET_BYTES + 1, &history).is_some());
        }
    }
}
