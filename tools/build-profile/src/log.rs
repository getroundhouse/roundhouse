//! Join Cargo's JSONL events by unit index. The registration order needn't match the order units run in.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::BufRead;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::memory::{Crate, Peaks, Samples};

#[derive(Deserialize)]
pub(crate) struct Metadata {
    packages: Vec<Package>,
    workspace_members: HashSet<String>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Unit {
    pub(crate) package: String,
    pub(crate) version: String,
    pub(crate) workspace: bool,
    #[serde(flatten)]
    pub(crate) target: Target,
    pub(crate) mode: String,
    pub(crate) features: Vec<String>,
    pub(crate) seconds: f64,
    #[serde(rename = "peak")]
    pub(crate) peak_bytes: u64,
    #[serde(flatten)]
    pub(crate) samples: Peaks,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Target {
    #[serde(rename = "target", alias = "name")]
    pub(crate) name: String,
    pub(crate) kind: String,
}

impl Unit {
    pub(crate) fn label(&self) -> String {
        let package = &self.package;
        let Target { name, kind } = &self.target;
        match (kind.as_str(), self.mode.as_str()) {
            ("lib", "test") => format!("{package} unit tests"),
            ("lib", _) => format!("{package} library"),
            ("test", _) => format!("{package} / {name} integration tests"),
            (_, "build") => format!("{package} / {name} {kind}"),
            (_, mode) => format!("{package} / {name} {kind} ({mode})"),
        }
    }

    fn process_key(&self) -> Crate {
        Crate { package: self.package.clone(), name: self.target.name.replace('-', "_"), test: self.mode == "test" }
    }
}

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum Event {
    UnitRegistered {
        index: usize,
        package_id: String,
        mode: String,
        target: Target,
        #[serde(default)]
        features: Vec<String>,
    },
    UnitFingerprint {
        status: String,
    },
    UnitStarted {
        index: usize,
        elapsed: f64,
    },
    UnitFinished {
        index: usize,
        elapsed: f64,
    },
    UnitPeakMemory {
        index: usize,
        bytes: u64,
    },
    #[serde(other)]
    Other,
}

#[derive(Default)]
struct Measurement {
    unit: Option<Unit>,
    start: Option<f64>,
    finish: Option<f64>,
    peak: Option<u64>,
}

pub(crate) fn read(input: impl BufRead, metadata: &Metadata, samples: &Samples) -> Result<Vec<Unit>> {
    let mut entries = BTreeMap::<usize, Measurement>::new();
    let mut counts = HashMap::<Crate, usize>::new();
    let packages: HashMap<_, _> = metadata.packages.iter().map(|p| (&p.id, p)).collect();
    let mut missing = metadata.workspace_members.clone();
    for (line, text) in input.lines().enumerate() {
        let event = serde_json::from_str(&text?).with_context(|| format!("reading Cargo log line {}", line + 1))?;
        match event {
            // --no-run registers doctests without compiling them.
            Event::UnitRegistered { mode, .. } if mode == "doctest" => {}
            Event::UnitRegistered { index, package_id, mode, target, features } => {
                let package = packages.get(&package_id).with_context(|| format!("unknown package {package_id}"))?;
                missing.remove(&package_id);
                let unit = Unit {
                    package: package.name.clone(),
                    version: package.version.clone(),
                    workspace: metadata.workspace_members.contains(&package_id),
                    target,
                    mode,
                    features,
                    seconds: 0.0,
                    peak_bytes: 0,
                    samples: Peaks::default(),
                };
                *counts.entry(unit.process_key()).or_default() += 1;
                entries.entry(index).or_default().unit = Some(unit);
            }
            Event::UnitFingerprint { status } => ensure!(status == "new", "Cargo reused build output ({status})"),
            Event::UnitStarted { index, elapsed } => entries.entry(index).or_default().start = Some(elapsed),
            Event::UnitFinished { index, elapsed } => entries.entry(index).or_default().finish = Some(elapsed),
            Event::UnitPeakMemory { index, bytes } => entries.entry(index).or_default().peak = Some(bytes),
            Event::Other => {}
        }
    }
    ensure!(!entries.is_empty() && missing.is_empty(), "incomplete Cargo profile, missing {missing:?}");
    entries
        .into_iter()
        .map(|(index, entry)| {
            let mut unit = entry.unit.with_context(|| format!("no registration for unit {index}"))?;
            let (start, finish) =
                entry.start.zip(entry.finish).with_context(|| format!("missing times for unit {index}"))?;
            unit.seconds = finish - start;
            unit.peak_bytes = entry.peak.with_context(|| format!("missing peak memory for unit {index}"))?;
            // Two feature sets can have the same process name. Keep Cargo's exact peaks and omit ambiguous samples.
            let key = unit.process_key();
            if counts[&key] == 1 {
                unit.samples = samples.processes.get(&key).copied().unwrap_or_default();
            }
            Ok(unit)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn metadata() -> Metadata {
        let packages = ["app", "dep"].map(|name| Package { id: name.into(), name: name.into(), version: "1".into() });
        Metadata { packages: packages.into(), workspace_members: HashSet::from(["app".into()]) }
    }

    fn events(index: usize, package: &str, mode: &str) -> String {
        let registration = json!({
            "reason": "unit-registered", "index": index, "package_id": package, "mode": mode,
            "target": { "kind": "lib", "name": package }
        });
        format!("{registration}\n")
    }

    fn measurements(index: usize, bytes: u64) -> String {
        [
            json!({"reason":"unit-fingerprint","index":index,"status":"new"}),
            json!({"reason":"unit-started","index":index,"elapsed":1}),
            json!({"reason":"unit-peak-memory","index":index,"bytes":bytes}),
            json!({"reason":"unit-finished","index":index,"elapsed":4}),
        ]
        .map(|event| event.to_string())
        .join("\n")
            + "\n"
    }

    #[test]
    fn unit_indexes_distinguish_library_and_tests_even_when_the_tests_finish_first() -> Result<()> {
        let mut log = events(0, "app", "build")
            + &events(1, "app", "test")
            + &events(2, "dep", "build")
            + &events(3, "app", "doctest")
            + &measurements(1, 250)
            + &measurements(2, 300)
            + &measurements(0, 100);
        let mut samples = Samples::default();
        samples.processes.insert(
            Crate { package: "app".into(), name: "app".into(), test: true },
            Peaks { rustc_bytes: None, mold_bytes: Some(240) },
        );

        let rows = read(log.as_bytes(), &metadata(), &samples)?;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].peak_bytes, 100);
        assert_eq!(rows[1].peak_bytes, 250);
        assert_eq!(rows[1].seconds.to_bits(), 3f64.to_bits());
        assert_eq!(rows[1].samples.mold_bytes, Some(240));
        assert!(rows[0].samples.mold_bytes.is_none());
        assert!(rows[1].samples.rustc_bytes.is_none());
        assert!(!rows[2].workspace);
        assert!(rows[1].workspace);

        log += &(events(4, "app", "test") + &measurements(4, 500));
        let repeated = read(log.as_bytes(), &metadata(), &samples)?;
        assert!(repeated.iter().all(|unit| unit.samples.mold_bytes.is_none()));
        let targets = crate::history::largest(&repeated, true);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].1.peak_bytes, 500);
        Ok(())
    }

    #[test]
    fn a_warm_or_incomplete_build_cannot_become_the_baseline() {
        let log = events(0, "app", "test") + &measurements(0, 100);
        for broken in [
            String::new(),
            events(0, "app", "build"),
            events(0, "dep", "build") + &measurements(0, 1),
            log.replace("unit-peak-memory", "unknown"),
            log.replace("unit-finished", "unknown"),
            log.replace("new", "fresh"),
        ] {
            assert!(read(broken.as_bytes(), &metadata(), &Samples::default()).is_err(), "{broken}");
        }
    }
}
