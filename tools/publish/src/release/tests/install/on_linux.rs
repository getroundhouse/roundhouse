//! What a Linux machine does with the script: it checks the feed's signature and the hub's archive against the feed
//! with OpenSSL 3, which these need at `/usr/bin/openssl`, as the script would find it.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::Child;

use distributions::Target;
use process::{Signal, signal_group};
use serde_json::Value;
use update_feed::Channel;

use super::installer::{Installer, NO_TERMINAL, RAN, archive, finished, hub, release};
use crate::release::feed::{HUB, compact, described, is_full, version_of};
use crate::release::tests::bench::Bench;

const UNSIGNED: &str = "isn't signed with Roundhouse's key";

fn nothing() -> Vec<PathBuf> {
    Vec::new()
}

fn published_hub(bench: &Bench, version: &str) -> PathBuf {
    bench.in_bucket(&bench.target.plan(version).hub.unwrap().archive.key)
}

/// Lists the newest hub as the archive now in the bucket, as whoever could write there would, and signs the feed as
/// `signer`'s runs do, which is with the releases' key only where it's the bench.
fn list_what_the_bucket_holds(bench: &Bench, signer: &Bench) {
    let feed = bench.in_bucket(&Channel::Stable.selection(bench.target.name()));
    let mut channel: Value = serde_json::from_slice(&fs::read(&feed).unwrap()).unwrap();
    let version = channel["version"].as_str().unwrap().to_owned();
    let mut held = described(&published_hub(bench, &version)).unwrap();
    held["FileName"] = bench.hub_name(&version).into();
    let assets = channel["Assets"].as_array_mut().unwrap();
    let newest = assets.iter_mut().find(|asset| is_full(asset).unwrap() && version_of(asset).unwrap() == version);
    newest.unwrap()[HUB] = held;
    fs::write(&feed, compact(&channel).unwrap()).unwrap();
    signer.sign_file(&feed);
}

/// Newest by number, which 0.1.10 is and by its letters isn't. Each processor has a different feed.
#[test]
fn it_installs_the_newest_stable_hub_for_its_machine_even_with_a_newer_edge_build() {
    let installer = Installer::new("linux-amd64");
    for version in ["0.1.9", "0.1.10"] {
        release(&installer.bench, version);
    }
    release(&installer.bench.on(Target::LinuxArm64), "0.1.9");
    installer.bench.release("0.1.11");

    for (processor, version) in [("x86_64", "0.1.10"), ("aarch64", "0.1.9"), ("arm64", "0.1.9")] {
        installer.machine("Linux", processor);

        let ran = installer.run(&["--user", "agent"]);

        assert_eq!((ran.status, ran.errors.as_str()), (Some(0), ""), "{processor}: {}", ran.said);
        let hub_ran = format!("sudo ran it\nthe hub of {version} {RAN}hub install --user agent\n");
        assert!(ran.said.contains(&hub_ran), "{processor}: {}", ran.said);
        assert_eq!(installer.left(), nothing(), "{processor}");
    }
}

/// As a script runs it with nobody there. Every test here runs it in a session with no terminal, and this is the one
/// that would say if that stopped being so.
#[test]
fn root_installs_it_with_no_sudo_and_no_terminal() {
    let installer = Installer::new("linux-amd64");
    release(&installer.bench, "0.1.1");
    installer.user(0);

    let ran = installer.run(&["--user", "agent"]);

    assert_eq!((ran.status, ran.errors.as_str()), (Some(0), ""), "{}", ran.said);
    let hub_ran = format!("the hub of 0.1.1 {RAN}hub install --user agent\n{NO_TERMINAL}\n");
    assert!(ran.said.contains(&hub_ran), "{}", ran.said);
    assert!(!ran.said.contains("sudo"), "{}", ran.said);
}

/// A `sudo` that would ask for a password refuses where there's no terminal to ask at, and the hub isn't run without
/// it.
#[test]
fn it_ends_as_the_install_did_or_as_a_sudo_that_wouldnt_run_it() {
    let installer = Installer::new("linux-amd64");
    let bench = &installer.bench;
    release(bench, "0.1.1");
    fs::write(published_hub(bench, "0.1.1"), archive(&[("roundhouse", "#!/bin/sh\nexit 7\n")])).unwrap();
    list_what_the_bucket_holds(bench, bench);

    for (sudo, ends_with) in [("exec \"$@\"", 7), ("exit 3", 3)] {
        installer.stand_in("sudo", sudo);

        let ran = installer.run(&[]);

        assert_eq!(ran.status, Some(ends_with), "{sudo}: {}{}", ran.said, ran.errors);
        assert_eq!(installer.left(), nothing(), "{sudo}");
    }
}

#[test]
fn a_feed_or_a_hub_that_isnt_what_the_release_signed_is_refused_and_nothing_of_it_runs() {
    let installer = Installer::new("linux-amd64");
    let bench = &installer.bench;
    release(bench, "0.1.1");
    release(bench, "0.1.2");
    let published = bench.held();
    let signature = bench.in_bucket(&format!("{}.sig", Channel::Stable.selection(bench.target.name())));
    let another_hub = || {
        fs::write(published_hub(bench, "0.1.2"), hub(bench.target, "0.1.2", "someone else's hub")).unwrap();
    };
    let a_feed_listing_it = || {
        another_hub();
        let signed = fs::read(&signature).unwrap();
        list_what_the_bucket_holds(bench, bench);
        fs::write(&signature, signed).unwrap();
    };
    let one_signed_with_another_key = || {
        another_hub();
        list_what_the_bucket_holds(bench, &Bench::new(bench.target));
    };
    let one_with_no_signature = || {
        a_feed_listing_it();
        fs::write(&signature, b"").unwrap();
    };
    let changes: [(&str, &dyn Fn(), &str); 4] = [
        ("another hub", &another_hub, "isn't the file the update feed lists"),
        ("a feed listing it", &a_feed_listing_it, UNSIGNED),
        ("one signed with another key", &one_signed_with_another_key, UNSIGNED),
        ("one with no signature", &one_with_no_signature, UNSIGNED),
    ];

    for (change, made, why) in changes {
        eprintln!("{change}");
        for (name, content) in &published {
            fs::write(bench.in_bucket(name), content).unwrap();
        }

        made();

        installer.assert_refused(why);
    }
}

/// Even one that would say every signature is good.
#[test]
fn an_openssl_that_cant_check_the_signature_is_named_and_nothing_is_taken_on_its_word() {
    let installer = Installer::new("linux-amd64");
    release(&installer.bench, "0.1.1");

    for version in ["OpenSSL 1.1.1w  11 Sep 2023", "LibreSSL 3.3.6"] {
        installer.stand_in("openssl", &format!("[ \"$1\" != version ] || echo \"{version}\""));

        installer.assert_refused(&format!("takes OpenSSL 3 or newer, and this machine's is: {version}"));
    }
}

#[test]
fn a_machine_no_hub_is_published_for_is_told_so() {
    let installer = Installer::new("linux-amd64");
    release(&installer.bench, "0.1.1");

    for (system, processor) in [("Darwin", "x86_64"), ("Linux", "riscv64"), ("FreeBSD", "amd64")] {
        installer.machine(system, processor);

        installer.assert_refused(&format!("this is {system} on {processor}"));
    }
}

/// A shell runs what it has read of a script as it reads the rest.
#[test]
fn a_download_of_the_script_that_s_cut_short_anywhere_runs_nothing() {
    let installer = Installer::new("linux-amd64");
    release(&installer.bench, "0.1.1");
    let server = installer.bench.serve();
    let script = installer.script(&server).into_bytes();
    let lines: Vec<usize> = (1..=script.len()).filter(|end| script[end - 1] == b'\n').collect();
    let last_line = lines[lines.len() - 2];
    // After each line but the last, and after each byte of the last but its closing brace.
    let cuts: BTreeSet<usize> = lines[..lines.len() - 1].iter().copied().chain(last_line..script.len() - 1).collect();

    for length in cuts {
        let ran = finished(installer.start(&script[..length], &[], &[]));

        let read = String::from_utf8_lossy(&script[length.saturating_sub(60)..length]);
        assert_eq!((ran.said.as_str(), installer.asked().exists()), ("", false), "{read}");
    }
    let whole = finished(installer.start(&script, &[], &[]));
    assert!(whole.said.contains(RAN), "{}{}", whole.said, whole.errors);
}

/// Ctrl-C reaches all a terminal is running, so the script and the install it waits on.
#[test]
fn ctrl_c_while_it_installs_ends_it_and_leaves_nothing_behind() {
    let installer = Installer::new("linux-amd64");
    release(&installer.bench, "0.1.1");
    let waits = installer.bench.dir().join("waits");
    let server = installer.bench.serve();

    let mut running = installer.start(installer.script(&server).as_bytes(), &[], &[("WAITS", &waits)]);
    let ended = |running: &mut Child| running.try_wait().is_ok_and(|ended| ended.is_some());
    waiting::thread::wait("the install to start", || waits.exists() || ended(&mut running));
    assert!(waits.exists(), "the install ended before starting");
    signal_group(running.id(), Signal::Interrupt);
    let ran = finished(running);

    assert!(ran.said.contains(RAN), "{}{}", ran.said, ran.errors);
    assert_eq!(ran.status, Some(1), "{}{}", ran.said, ran.errors);
    assert_eq!(installer.left(), nothing());
}
