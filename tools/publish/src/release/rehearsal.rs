//! Rehearse an unsigned release offline. Only earlier releases use stand-in packages.

use std::fs;
use std::path::PathBuf;

use anyhow::ensure;
use distributions::BRIDGE_WORKER;

use super::{Floors, Run, feed, merge, sample};
use crate::signed::{Signed, write_pair};

pub(crate) fn rehearse(mut run: Run, version: &str, floors: &Floors) -> anyhow::Result<Vec<PathBuf>> {
    ensure!(!run.base().try_exists()? && !run.feed().try_exists()?, "use a fresh package directory for a rehearsal");
    // Derive the expected steps from the publisher's build. Using the package's floors.json here would
    // invent a predecessor for any unsupported jump it claimed. update-steps checks the live history.
    previous_releases(&mut run, version, u64::from(update_feed::FLOORS.workers.oldest))?;
    merge::metadata(&run, version, 10, floors)
}

fn previous_releases(run: &mut Run, version: &str, through: u64) -> anyhow::Result<()> {
    let signer = sample::signer()?;
    run.key = sample::public(&signer)?;
    let scratch = tempfile::tempdir_in(&run.dir)?;
    let earlier = Run { dir: scratch.path().to_owned(), ..*run };
    let candidate = feed::parse_version(version)?;
    // Start after the original host's database step. Each release connects two worker versions,
    // starting with the 6–7 release an app on the original host can take.
    for oldest in BRIDGE_WORKER..through {
        let previous = format!("0.1.{}", 1000 + oldest);
        ensure!(candidate > feed::parse_version(&previous)?, "expected a build newer than {previous}");
        let supported = Floors { oldest, newest: oldest + 1, updates_from: Some("0.1.870".to_owned()) };
        sample::pack(&earlier, &previous, 1)?;
        let file = fs::read(merge::merge(&earlier, &previous, 1, &supported)?)?;
        let signature = signer.sign(&file).as_ref().to_vec();
        write_pair(&earlier.base(), &earlier.selection(), &Signed { file, signature })?;
    }
    if earlier.base().try_exists()? {
        fs::rename(earlier.base(), run.base())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use distributions::Target;
    use update_feed::{Channel, Feed};

    use super::*;

    #[test]
    fn later_protocol_breaks_keep_every_intermediate_step_even_after_pruning() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::LinuxArm64;
        let mut run = Run { dir: dir.path().to_owned(), target, channel: Channel::Edge, key: update_feed::KEY };
        let version = "0.1.2550";
        previous_releases(&mut run, version, 9).unwrap();
        sample::pack(&run, version, 2).unwrap();
        let floors = Floors { oldest: 9, newest: 10, updates_from: Some("0.1.870".to_owned()) };
        let feed = merge::merge(&run, version, 1, &floors).unwrap();
        let feed: Feed = serde_json::from_slice(&fs::read(feed).unwrap()).unwrap();

        let mut installed = "0.1.900";
        for workers in 6..=9 {
            let updates = feed.hub_updates(installed, workers).unwrap();
            assert_eq!(updates.len(), 1, "from {installed} with Worker {workers}");
            installed = updates[0].0;
        }
        assert_eq!(installed, version);
    }
}
