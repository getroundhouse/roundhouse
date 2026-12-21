use std::fs;

use super::bench::{another_key, each, refused};
use crate::release::Run;

#[test]
fn the_check_reads_what_apps_read() {
    each(|bench| {
        bench.release("0.1.1");
        let run = bench.release("0.1.2");

        let served = bench.check(&run, "0.1.2", 1).unwrap();

        let mut expected = Vec::new();
        for (version, kinds) in [("0.1.1", &["Full"][..]), ("0.1.2", &["Full", "Delta"][..])] {
            for kind in kinds {
                let size = if *kind == "Full" { 19 } else { 20 };
                expected.push(format!("{version} {kind} {} {size}", bench.package_name(version, kind)));
                if *kind == "Full" && bench.target.has_hub() {
                    expected.push(format!("{version} Hub {} 18", bench.hub_name(version)));
                    if let Some(name) = bench.target.worker_archive(version) {
                        expected.push(format!("{version} Worker {name} 6"));
                    }
                }
            }
        }
        assert_eq!(served, expected);
    });
}

#[test]
fn the_check_refuses_a_feed_or_package_apps_wouldn_t_get() {
    each(|bench| {
        let first = bench.release("0.1.1");
        let run = bench.release("0.1.2");
        let pair = [bench.feed(), bench.signature()];
        let put = |from: &Run, folder: &str, name: &str| {
            fs::copy(from.dir.join(folder).join(name), bench.in_bucket(name)).unwrap();
        };

        // Such as a cache still serving the last feed.
        for name in &pair {
            put(&first, "feed", name);
        }
        refused(bench.check(&run, "0.1.2", 2), "doesn't serve the feed this run published");

        for name in &pair {
            put(&run, "feed", name);
        }
        let package = bench.target.plan("0.1.2").desktop.full;
        fs::remove_file(bench.in_bucket(&package)).unwrap();
        refused(bench.check(&run, "0.1.2", 1), &format!("{package} is missing"));

        fs::write(bench.in_bucket(&package), "cut short").unwrap();
        refused(bench.check(&run, "0.1.2", 1), &format!("{package} is 9 bytes"));

        fs::copy(run.releases().join(bench.package_name("0.1.2", "Full")), bench.in_bucket(&package)).unwrap();
        bench.check(&run, "0.1.2", 1).unwrap();
        let with_another_key = Run { dir: run.dir.clone(), target: run.target, key: another_key() };
        refused(bench.check(&with_another_key, "0.1.2", 1), "doesn't match the app's key");
        refused(bench.check(&run, "0.1.3", 1), "the published feed doesn't list 0.1.3");
        refused(bench.check(&bench.work(), "0.1.2", 1), "so this run published nothing to check");
    });
}

#[test]
fn the_check_refuses_a_hub_archive_or_its_record_a_hub_wouldn_t_get() {
    each(|bench| {
        if !bench.target.has_hub() {
            return;
        }
        bench.release("0.1.1");
        let run = bench.release("0.1.2");
        let plan = bench.target.plan("0.1.2");
        let record = bench.record_name("0.1.2");
        for file in std::iter::once(plan.hub.unwrap().archive).chain(plan.worker) {
            let name = file.key;
            fs::remove_file(bench.in_bucket(&name)).unwrap();
            refused(bench.check(&run, "0.1.2", 1), &format!("{name} is missing"));
            fs::copy(run.releases().join(file.file), bench.in_bucket(&name)).unwrap();
        }
        fs::remove_file(bench.in_bucket(&record)).unwrap();
        let unrecorded = bench.check(&run, "0.1.2", 2);
        refused(unrecorded, "doesn't serve the record of the hub's archive this run published");

        fs::copy(run.feed().join(&record), bench.in_bucket(&record)).unwrap();
        bench.check(&run, "0.1.2", 1).unwrap();
    });
}
