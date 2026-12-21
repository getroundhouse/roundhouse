use std::collections::BTreeMap;
use std::path::Path;

use super::rust_standards::{add_rust_files, covered_crates};
use super::wall_time;
use super::workspace::workspace;

fn sources() -> impl Iterator<Item = (String, String)> {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut files = Vec::new();
    for dir in covered_crates(metadata) {
        add_rust_files(&dir, &mut files);
    }
    // Some workspace members sit inside others.
    files.sort();
    files.dedup();
    assert!(files.len() > 100, "found only {} files, so this isn't looking in the right place", files.len());
    files.into_iter().map(move |file| {
        let path = file.strip_prefix(root).unwrap().display().to_string().replace('\\', "/");
        (path, std::fs::read_to_string(file).unwrap())
    })
}

#[test]
fn a_test_waits_for_a_condition_or_a_signal() {
    let mut sites = Vec::new();
    for (path, source) in sources() {
        sites.extend(wall_time::waits(&path, &source).into_iter().map(|site| format!("{path} {site}")));
    }

    let (added, stale) = changes(sites, include_str!("wall_time.txt"));
    assert!(
        added.is_empty() && stale.is_empty(),
        "Wait for a condition with waiting::thread::wait, waiting::task::wait or Ui::wait, or a signal with \
         waiting::task::for_signal or recv_timeout(waiting::LIMIT). Move a controlled clock to test timers. \
         See docs/standards/testing.md.\nNew waits or stopwatch assertions:\n{}\n\
         Remove stale sites from wall_time.txt:\n{}",
        added.join("\n"),
        stale.join("\n")
    );
}

/// Count repeated calls in one function separately. Moving a line or changing its indentation costs nothing.
fn changes(sites: Vec<String>, baseline: &str) -> (Vec<String>, Vec<String>) {
    let mut counts = BTreeMap::new();
    for site in sites {
        *counts.entry(site).or_insert(0) += 1;
    }
    for line in baseline.lines() {
        let (count, site) = line.split_once(' ').unwrap();
        let count: i32 = count.parse().unwrap();
        assert!(count > 0, "empty entry in wall_time.txt: {site}");
        *counts.entry(site.to_owned()).or_insert(0) -= count;
    }
    let mut added = Vec::new();
    let mut stale = Vec::new();
    for (site, count) in counts {
        if count > 0 {
            added.push(format!("{count} {site}"));
        } else if count < 0 {
            stale.push(format!("{} {site}", -count));
        }
    }
    (added, stale)
}

#[test]
fn another_call_in_the_same_function_and_a_removed_call_both_change_the_count() {
    let baseline = "1 a\n2 b";
    let (added, stale) = changes(vec!["a".into(), "a".into(), "b".into()], baseline);
    assert_eq!(added, ["1 a"]);
    assert_eq!(stale, ["1 b"]);
}

/// A sleep up to this is a pace for checking on something, as in `until [ -e ready ]; do sleep 0.05; done`.
const LONGEST_POLL: f64 = 0.05;

/// A sleep from this holds a process up until it's stopped, which nothing waits out.
const SHORTEST_HOLD: f64 = 30.0;

fn sleeps(text: &str) -> Vec<(usize, f64)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for (at, _) in line.match_indices("sleep ") {
            let after = &line[at + "sleep ".len()..];
            let number: String = after.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let starts_a_word = at == 0 || !line.as_bytes()[at - 1].is_ascii_alphanumeric();
            if let (true, Ok(seconds)) = (starts_a_word, number.parse()) {
                found.push((index + 1, seconds));
            }
        }
    }
    found
}

#[test]
fn a_sleep_either_paces_a_check_or_holds_a_process_until_its_stopped() {
    let mut timed = Vec::new();
    for (path, source) in sources() {
        for (line, seconds) in sleeps(&source) {
            if seconds > LONGEST_POLL && seconds < SHORTEST_HOLD {
                timed.push(format!("{path}:{line}: sleep {seconds}"));
            }
        }
    }
    assert!(
        timed.is_empty(),
        "a sleep of a set time races what it's meant to wait for, so wait for a file or a gate, polling at most every \
         {LONGEST_POLL}s, or hold the process with one of at least {SHORTEST_HOLD}s until it's stopped: {timed:#?}"
    );
}

#[test]
fn sleeps_are_found_wherever_a_line_has_them() {
    // Its own sleeps are spelt with an escaped space, so the file doesn't have the one it's to find.
    let text = "let a = \"sleep\x202\";\n\"until [ -e x ]; do sleep 0.05; done; sleep 60\"\nnosleep\x205; sleepy 3";
    assert_eq!(sleeps(text), [(1, 2.0), (2, 0.05), (2, 60.0)]);
}
