//! One publisher at a time promotes the same version across targets. Each public feed has
//! its own signature. All targets must reach staging before any public feed can advance.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use distributions::Target;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use update_feed::{Channel, UpdateFeedKey};

use super::candidate::{self, SourceFeed};
use super::feed::{assets_of, newest_full, parse_version, version_of};
use super::manifest::stored;
use super::{Run, channel, floors};
use crate::signed::{Signed, read_pair, write, write_pair};
use crate::store::{Folder, Store};

pub(crate) struct Job<'a> {
    pub(crate) work: &'a Path,
    pub(crate) to: Channel,
    pub(crate) key: UpdateFeedKey,
}

#[derive(Serialize, Deserialize)]
struct Candidate {
    from: Channel,
    to: Channel,
    version: String,
}

struct Promotion {
    run: Run,
    from: Channel,
    pair: Signed,
    started: bool,
    before: Vec<Value>,
    after: Vec<Value>,
}

impl Job<'_> {
    pub(crate) fn validate(&self, from: Channel) -> anyhow::Result<()> {
        ensure!(channel::accepts(self.to, Some(from)), "cannot promote from {} to {}", from.name(), self.to.name());
        Ok(())
    }

    pub(super) fn run(&self, target: Target) -> Run {
        Run { dir: self.work.to_owned(), target, channel: self.to, key: self.key }
    }

    fn verified(&self, pair: &Signed, target: Target) -> anyhow::Result<Candidate> {
        self.key.verify(&pair.file, &pair.signature)?;
        let assets = assets_of(&pair.file)?;
        let version = version_of(newest_full(&assets)?.context("no full release in destination feed")?)?;
        let from =
            channel::check_target(&target.app_on(version, self.to), &pair.file)?.context("missing promotion source")?;
        Ok(Candidate { from, to: self.to, version: version.to_owned() })
    }

    /// An interrupted promotion must finish before the next one can replace its staged copies.
    fn baseline(&self, store: &dyn Store) -> anyhow::Result<Option<String>> {
        let versions = Target::ALL
            .par_iter()
            .map(|&target| {
                let Some(pair) = Signed::get(store, &self.to.selection(target.name()))? else { return Ok(None) };
                let current =
                    self.verified(&pair, target).context("invalid destination feed, check staged publication")?;
                Ok(Some(current.version))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        ensure!(versions.windows(2).all(|w| w[0] == w[1]), "publication interrupted, resume it first");
        Ok(versions.into_iter().next().flatten())
    }

    pub(crate) fn prepare(
        &self,
        store: &dyn Store,
        from: Channel,
        requested: Option<String>,
    ) -> anyhow::Result<Option<String>> {
        self.validate(from)?;
        let old = self.baseline(store)?;
        let version = if let Some(version) = requested {
            ensure!(
                Some(parse_version(&version)?) > old.as_deref().map(parse_version).transpose()?,
                "{version} does not advance {}",
                self.to.name()
            );
            version
        } else {
            let Some(version) = candidate::newest(store, self.key, from, old.as_deref())? else { return Ok(None) };
            version
        };
        candidate::prepare(store, self.key, from, &version, self.work)?;
        let selected = Candidate { from, to: self.to, version };
        write(&self.work.join("candidate.json"), &serde_json::to_vec(&selected)?)?;
        Ok(Some(selected.version))
    }

    /// Recompute only from signed inputs. The signing step has no bucket credentials.
    pub(crate) fn merge(&self, version: &str) -> anyhow::Result<Vec<PathBuf>> {
        let selected: Candidate = serde_json::from_slice(&std::fs::read(self.work.join("candidate.json"))?)?;
        ensure!(selected.version == version && selected.to == self.to, "different prepared candidate");
        self.validate(selected.from)?;
        let inputs = Folder(self.work.join("feed"));
        let mut paths = Vec::new();
        for target in Target::ALL {
            let run = self.run(target);
            let source =
                SourceFeed::read(&inputs, self.key, target, selected.from)?.context("missing prepared source feed")?;
            let steps = source.steps(version)?;
            let mut manifest = None;
            for (i, full) in steps.iter().enumerate() {
                let plan = run.plan(version_of(full)?);
                let (pair, build) = stored(&inputs, &run, &plan)?.context("missing prepared manifest")?;
                ensure!(
                    build.assets(&plan.manifest, None).first() == Some(full),
                    "manifest disagrees with source feed"
                );
                floors::steps_from(&steps[..i], plan.version, &build.floors)?;
                if plan.version == version {
                    manifest = Some(pair.file);
                }
            }
            let plan = run.plan(version);
            let path = run.feed().join(&plan.current);
            let bytes = manifest.context("candidate absent from upgrade path")?;
            write(&path, &channel::selection(&plan, &bytes, &steps, Some(selected.from))?)?;
            paths.push(path);
        }
        Ok(paths)
    }

    /// Stage separately so an interruption during signing or staging cannot advance a target.
    pub(crate) fn upload(&self, store: &dyn Store, version: &str) -> anyhow::Result<()> {
        let selected = parse_version(version)?;
        let old = self.baseline(store)?;
        ensure!(
            Some(selected) > old.as_deref().map(parse_version).transpose()?,
            "{} already at or past {version}",
            self.to.name()
        );
        let pairs = Target::ALL
            .into_iter()
            .map(|target| {
                let feed = self.to.selection(target.name());
                let pair = read_pair(&self.work.join("feed"), &feed)?.with_context(|| format!("missing {feed}"))?;
                ensure!(self.verified(&pair, target)?.version == version, "different version for {}", target.name());
                Ok((feed, pair))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        for (feed, pair) in pairs {
            pair.activate(store, &format!("staging/{feed}"))?;
        }
        self.resume(store, version)
    }

    /// A lost runner can resume from the signed staging pairs without the signing key or its workspace.
    pub(crate) fn resume(&self, store: &dyn Store, version: &str) -> anyhow::Result<()> {
        parse_version(version)?;
        let promotions = Target::ALL
            .par_iter()
            .map(|&target| {
                self.inspect(store, target, version)
                    .with_context(|| format!("checking {} for {}", self.to.name(), target.name()))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        ensure!(promotions.windows(2).all(|p| p[0].from == p[1].from), "mixed promotion sources");

        // The source publisher replaces its feed before pruning. A prune that read the old staging
        // pair could still be deleting files we just verified. Check after staging, once per promotion.
        // Later prunes see the staged pairs, even during recovery.
        let hold = super::hold::Hold::read(store, self.to)?;
        if !promotions.iter().any(|p| p.started) {
            promotions.par_iter().try_for_each(|p| -> anyhow::Result<()> {
                if let Some(hold) = &hold
                    && hold.covers(p.from, version, p.run.target, &p.after)?
                {
                    return Ok(());
                }
                let source = SourceFeed::read(store, self.key, p.run.target, p.from)?
                    .context("missing source feed after staging")?;
                ensure!(source.steps(version)? == p.after, "upgrade path changed before promotion");
                Ok(())
            })?;
        }

        for promotion in &promotions {
            let plan = promotion.run.plan(version);
            super::upload::publish_downloads(store, &plan)?;
            if !promotion.pair.reads_back(store, &plan.current)? {
                promotion.pair.activate(store, &plan.current)?;
            }
        }
        if let Some(hold) = hold {
            hold.release(store, self.to, version)?;
        }
        for promotion in promotions {
            let candidates = promotion.before.iter().collect::<Vec<_>>();
            super::upload::prune(store, &promotion.run, &candidates, Some(&promotion.after))?;
        }
        Ok(())
    }

    fn inspect(&self, store: &dyn Store, target: Target, version: &str) -> anyhow::Result<Promotion> {
        let run = self.run(target);
        let feed = run.selection();
        let [(_, live), (_, staged)] = Signed::candidates(store, &feed)?;
        let pair = staged.context("missing staged destination feed")?;
        let staged = self.verified(&pair, target)?;
        ensure!(staged.version == version, "expected staged version {version}, found {}", staged.version);
        let (started, before) = match live {
            Some(published) if run.matches(&published) => {
                let current = self.verified(&published, target)?;
                ensure!(
                    parse_version(&current.version)? < parse_version(version)? || published == pair,
                    "stale promotion"
                );
                (published == pair, assets_of(&published.file)?)
            }
            // The live JSON and signature are written separately. Either half can already be the staged version.
            Some(partial) => {
                ensure!(
                    partial.file == pair.file || partial.signature == pair.signature,
                    "invalid live destination feed"
                );
                (true, Vec::new())
            }
            None => (false, Vec::new()),
        };
        write_pair(&run.feed(), &feed, &pair)?;
        let after = assets_of(&pair.file)?;
        for (i, full) in after.iter().enumerate() {
            let plan = run.plan(version_of(full)?);
            let build = super::prepare::collect_build(store, &run, &plan, &pair, full, plan.version == version)?;
            floors::steps_from(&after[..i], plan.version, &build.floors)?;
            build.verify_files(store, &plan, &[full])?;
        }
        Ok(Promotion { run, from: staged.from, pair, started, before, after })
    }
}
