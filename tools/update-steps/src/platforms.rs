use std::time::Duration;

use anyhow::Context as _;
use distributions::Target;
use fetching::{FetchError, Fetcher};
use update_feed::{Feed, Floors, KEY, RELEASES_URL, Stranded};

/// As `FEED_LIMIT_BYTES` in the app's `updates::source` has it.
const FEED_LIMIT_BYTES: u64 = 1024 * 1024;

pub(crate) fn leave_a_step(floors: Floors) -> anyhow::Result<()> {
    let fetcher = Fetcher::new(Duration::from_secs(60));
    let mut stranded = Vec::new();
    for target in Target::ALL {
        let (feed, check) = published(&fetcher, target, floors)?;
        if let Some(why) = feed.stranded_by(check)? {
            stranded.push(format!("{}: {}", target.name(), said(why, floors)));
        }
    }
    anyhow::ensure!(
        stranded.is_empty(),
        "This build would leave an app with no release to step to:\n{}\nA break in the worker protocol merges only once \
         each platform has published a release with the one before, and a build updates only from a \
         release each platform keeps for apps to step to, as \"A break in the worker protocol\" in \
         docs/standards/merging.md says. Queue it again once they have.",
        stranded.join("\n")
    );
    println!(
        "A build with these floors leaves every app on {} a release to step to.",
        Target::ALL.map(Target::name).join(", ")
    );
    Ok(())
}

/// An empty private origin returns 403 or 404. In that case check the original signed feed, including
/// all its database steps. Never switch hosts after receiving a channel document.
fn published(fetcher: &Fetcher, target: Target, floors: Floors) -> anyhow::Result<(Feed, Floors)> {
    let url = format!("{RELEASES_URL}/{}", target.selection());
    let (url, bytes, current) = match fetcher.bytes(&url, FEED_LIMIT_BYTES) {
        Ok(bytes) => (url, bytes, true),
        Err(FetchError::Status { status: 403 | 404, .. }) => {
            let url = format!("https://f001.backblazeb2.com/file/getroundhouse-releases/{}", target.feed());
            let bytes = fetcher.bytes(&url, FEED_LIMIT_BYTES)?;
            (url, bytes, false)
        }
        Err(error) => return Err(error.into()),
    };
    KEY.verify(&bytes, &fetcher.bytes(&format!("{url}.sig"), 64)?)?;
    let feed: Feed = serde_json::from_slice(&bytes).with_context(|| format!("reading {url}"))?;
    anyhow::ensure!(feed.releases().next().is_some(), "no full release at {url}");
    if !current {
        return Ok((feed, floors));
    }
    let channel: serde_json::Value = serde_json::from_slice(&bytes)?;
    anyhow::ensure!(channel["target"] == target.name(), "wrong target at {url}");
    Ok((feed, channel_floors(floors)))
}

/// A channel only contains upgrades after the bridge. Always check workers against its newest release.
fn channel_floors(mut floors: Floors) -> Floors {
    if floors.release.is_some_and(|floor| distributions::covered_by_bridge(floor, u64::from(floors.workers.oldest))) {
        floors.release = None;
    }
    floors
}

fn said(why: Stranded<'_>, floors: Floors) -> String {
    let (speaks, from) = (floors.workers, floors.release.unwrap_or("any"));
    match why {
        Stranded::Workers(newest) => {
            let its = newest.worker_versions.map_or(0, |versions| versions.newest);
            format!("{}'s hub runs workers of protocol {its}, and this one speaks {speaks}", newest.version)
        }
        Stranded::Release(newest) => format!("the newest release is {}, older than {from}", newest.version),
        Stranded::NotKept => format!("{from} isn't a release the feed keeps for apps to step to"),
        Stranded::PastTheWorkerStep(Some(last)) => format!(
            "{from} is newer than {}, the last release whose hub doesn't speak workers of protocol {}",
            last.version, speaks.oldest
        ),
        Stranded::PastTheWorkerStep(None) => {
            format!(
                "no release in the feed is from before workers of protocol {}, so none can be a floor",
                speaks.oldest
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_database_step_already_on_the_original_host_is_satisfied() {
        let feed: Feed = serde_json::from_str(
            r#"{"Assets":[
            {"Type":"Full","Version":"0.1.2355","WorkerVersions":{"oldest":5,"newest":6},"UpdatesFrom":"0.1.870"}
        ]}"#,
        )
        .unwrap();
        let mut floors = update_feed::FLOORS;
        floors.workers.oldest = 5;
        floors.workers.newest = 6;
        floors.release = Some("0.1.870");
        assert_eq!(feed.stranded_by(channel_floors(floors)).unwrap(), None);
        floors.release = Some("0.1.2354");
        assert_eq!(feed.stranded_by(channel_floors(floors)).unwrap(), Some(Stranded::NotKept));
        floors.release = Some("0.1.870");
        floors.workers.oldest = 7;
        floors.workers.newest = 8;
        assert!(matches!(feed.stranded_by(channel_floors(floors)).unwrap(), Some(Stranded::Workers(_))));
    }
}
