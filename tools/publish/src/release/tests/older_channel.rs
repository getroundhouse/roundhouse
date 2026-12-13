//! A channel that took over from an older one publishes that one's feed too, for an app or a hub packaged before the
//! change. Each test here runs on the channels that took over from one.

use std::fs;

use super::bench::{Bench, each, floors, refused, these};
use crate::channel::Channel;
use crate::release::feed::{assets_of, feed_of, file_matches, file_name, files_of, of_version};
use crate::release::json::Json;
use crate::release::{bridge, upload};

/// Runs a test on each channel that took over from an older one, with the name of that one's feed.
fn each_that_took_over(test: impl Fn(&Bench, &str)) {
    let took_over: Vec<&Channel> = Channel::all().iter().filter(|channel| channel.older_feed().is_some()).collect();
    assert_eq!(took_over.len(), 2, "the Mac and amd64 Windows took over from an older channel");
    for channel in took_over {
        eprintln!("on {}", channel.name);
        test(&Bench::new(channel), &channel.older_feed().unwrap());
    }
}

/// What the older channel published before this one was named: a full package of each release, whose hub speaks the
/// worker versions given, and a delta to each after the first, in the bucket under a signed feed.
fn published_on_the_older_channel(bench: &Bench, older: &str, releases: &[(&str, (u64, u64))]) -> Vec<Json> {
    let channel = older.strip_prefix("releases.").unwrap().strip_suffix(".json").unwrap();
    let mut assets = Vec::new();
    for (number, (version, speaks)) in releases.iter().enumerate() {
        for kind in ["Full", "Delta"].into_iter().take(if number == 0 { 1 } else { 2 }) {
            let name = format!("Roundhouse-{version}-{channel}-{}.nupkg", kind.to_lowercase());
            let content = format!("{kind} {version} of {channel}");
            fs::write(bench.in_bucket(&name), &content).unwrap();
            let mut asset = bench.asset(&name, version, kind, &content);
            if kind == "Full" {
                floors(*speaks, None).say_on(&mut asset);
            }
            assets.push(asset);
        }
    }
    fs::write(bench.in_bucket(older), feed_of(assets.clone()).unwrap()).unwrap();
    bench.sign_file(&bench.in_bucket(older));
    assets
}

#[test]
fn an_app_on_the_older_channel_is_offered_the_newest_full_package_and_those_it_steps_to() {
    each_that_took_over(|bench, _| {
        bench.release_of("0.1.1", 10, &floors((3, 4), None));
        bench.release_of("0.1.2", 10, &floors((4, 5), None));
        bench.release_of("0.1.3", 10, &floors((4, 5), None));

        // Not the deltas, which start from the release before, where such an app isn't. Also 0.1.1, the newest whose
        // hub speaks workers of protocol 3, for an app with those at work. Each package is this channel's, so an app
        // that takes it looks here from then on.
        let offered = [bench.full("0.1.1"), bench.full("0.1.3")].concat();
        assert_eq!(offered.len(), 2);
        assert_eq!(bench.offered_on_the_older_channel(), offered);
        assert_eq!(file_name(&offered[1]).unwrap(), bench.package_name("0.1.3", "Full"));
        for file in offered.iter().flat_map(files_of) {
            let name = file_name(file).unwrap();
            assert!(file_matches(&bench.in_bucket(name), file).unwrap(), "{name}");
        }
    });
}

#[test]
fn a_first_release_takes_over_the_older_channel_s_feed_so_its_apps_step_as_before() {
    each_that_took_over(|bench, older| {
        let was = published_on_the_older_channel(bench, older, &[("0.1.1", (3, 4)), ("0.1.2", (4, 5))]);

        let run = bench.release_of("0.1.3", 1, &floors((4, 5), None));

        // No delta from the older channel's 0.1.2, which no app would take. 0.1.1 stays, the last before the break,
        // as the older channel's package.
        assert_eq!(bench.published(), these(&[("0.1.1", "Full"), ("0.1.3", "Full")]));
        assert_eq!(bench.full("0.1.1"), [was[0].clone()]);
        assert_eq!(bench.offered_on_the_older_channel(), [vec![was[0].clone()], bench.full("0.1.3")].concat());
        bench.assert_packages_match();
        for gone in &was[1..] {
            let name = file_name(gone).unwrap();
            assert!(!bench.in_bucket(name).exists(), "{name}");
        }
        bench.check(&run, "0.1.3", 1).unwrap();
        let kept = file_name(&was[0]).unwrap();
        fs::remove_file(bench.in_bucket(kept)).unwrap();
        refused(bench.check(&run, "0.1.3", 1), &format!("{kept} is missing"));
    });
}

#[test]
fn an_older_channel_s_feed_that_isn_t_signed_or_offers_more_is_refused_before_anything_goes_up() {
    each_that_took_over(|bench, older| {
        bench.release("0.1.1");
        let run = bench.merged("0.1.2");
        let written = bridge(&run, "0.1.2").unwrap().unwrap();
        let uploading = || upload(&bench.bucket(), &run, "0.1.2");

        refused(uploading(), &format!("{older} isn't signed"));
        let merged = assets_of(&fs::read(run.feed().join(bench.feed())).unwrap()).unwrap();
        let more: Vec<Json> = of_version(&merged, "0.1.2").unwrap().into_iter().cloned().collect();
        fs::write(&written, feed_of(more).unwrap()).unwrap();
        bench.sign_file(&written);
        refused(uploading(), "should offer only 0.1.2's full package");

        assert_eq!(bench.published(), these(&[("0.1.1", "Full")]));
        assert_eq!(bench.offered_on_the_older_channel(), bench.full("0.1.1"));
        assert!(!bench.in_bucket(&bench.package_name("0.1.2", "Full")).exists());
    });
}

#[test]
fn the_check_reads_the_older_channel_s_feed_as_apps_do() {
    each_that_took_over(|bench, older| {
        let first = bench.release("0.1.1");
        let run = bench.release("0.1.2");
        bench.check(&run, "0.1.2", 1).unwrap();

        // Such as a cache still serving the last feed.
        for name in [older.to_owned(), format!("{older}.sig")] {
            fs::copy(first.bridge().join(&name), bench.in_bucket(&name)).unwrap();
        }
        let stale = bench.check(&run, "0.1.2", 2);

        refused(stale, &format!("doesn't serve the {older} this run published"));
    });
}

#[test]
fn a_channel_that_took_over_from_none_writes_no_older_feed_to_sign() {
    each(|bench| {
        let run = bench.merged("0.1.1");

        let written = bridge(&run, "0.1.1").unwrap();

        let expected = bench.channel.older_feed().map(|older| run.bridge().join(older));
        assert_eq!(written, expected);
    });
}
